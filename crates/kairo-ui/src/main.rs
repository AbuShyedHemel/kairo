// SPDX-License-Identifier: GPL-3.0-or-later

mod cli;
mod dbus_client;
mod views;

use anyhow::Result;
use clap::Parser;
use cli::{Cli, Commands, TopbarAction};
use dbus_client::KairoClient;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{CssProvider, gdk, gio};
use kairo_core::config::TopBarWidget;
use kairo_core::url_cleaner::clean_url;
use libadwaita as adw;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
use views::clipboard_tab::ClipboardTab;
use views::energy_tab::EnergyTab;
use views::mixer_tab::MixerTab;
use views::settings_window::SettingsTab;
use views::system_tab::SystemTab;
use views::tools_tab::ToolsTab;
use views::topbar_tab::TopBarTab;

const APP_ID: &str = "io.github.abushyedhemel.Kairo";

fn main() -> Result<()> {
    let args = Cli::parse();

    if let Some(cmd) = args.command {
        return run_cli_command(cmd);
    }

    let initial_tab = if args.settings {
        "settings".to_string()
    } else if args.topbar {
        "topbar".to_string()
    } else {
        args.panel.unwrap_or_else(|| "system".to_string())
    };

    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

    let stack_ref: Rc<RefCell<Option<gtk4::Stack>>> = Rc::new(RefCell::new(None));
    let stack_for_cmd = stack_ref.clone();
    let default_tab = initial_tab.clone();

    app.connect_command_line(move |app, cmdline| {
        let mut target_tab = default_tab.clone();
        let args = cmdline.arguments();
        let mut idx = 1;
        while idx < args.len() {
            let s = args[idx].to_string_lossy();
            if s == "--settings" {
                target_tab = "settings".to_string();
            } else if s == "--topbar" {
                target_tab = "topbar".to_string();
            } else if let Some(val) = s.strip_prefix("--panel=") {
                target_tab = val.to_string();
            } else if s == "--panel"
                && let Some(next) = args.get(idx + 1)
            {
                target_tab = next.to_string_lossy().into_owned();
                idx += 1;
            }
            idx += 1;
        }

        if let Some(win) = app.active_window() {
            if let Some(st) = stack_for_cmd.borrow().as_ref()
                && st.child_by_name(&target_tab).is_some()
            {
                st.set_visible_child_name(&target_tab);
            }
            win.present();
        } else {
            let st = build_main_window(app, &target_tab);
            *stack_for_cmd.borrow_mut() = st;
        }
        0.into()
    });

    app.run();
    Ok(())
}

fn run_cli_command(cmd: Commands) -> Result<()> {
    match cmd {
        Commands::CleanUrl { url } => {
            if let Some(res) = clean_url(&url) {
                println!("{}", res.cleaned);
            } else {
                println!("{url}");
            }
            return Ok(());
        }
        Commands::Status { json } => {
            let client = KairoClient::connect_or_spawn()?;
            let snap = client.snapshot()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&snap)?);
            } else {
                println!("{}", snap.top_bar_summary);
            }
        }
        Commands::KeepAwake { minutes } => {
            let client = KairoClient::connect_or_spawn()?;
            let st = client.toggle_keep_awake(minutes)?;
            println!(
                "Keep Awake: {} ({})",
                if st.active { "active" } else { "off" },
                st.mode_label
            );
        }
        Commands::MicMute => {
            let client = KairoClient::connect_or_spawn()?;
            let muted = client.toggle_mic_mute()?;
            println!("Microphone: {}", if muted { "muted" } else { "active" });
        }
        Commands::Toggle { id, state } => {
            let client = KairoClient::connect_or_spawn()?;
            let on = matches!(
                state.to_ascii_lowercase().as_str(),
                "on" | "true" | "1" | "enable"
            );
            client.set_feature_enabled(&id, on)?;
            println!("{id}: {}", if on { "enabled" } else { "disabled" });
        }
        Commands::Topbar { action } => {
            let client = KairoClient::connect_or_spawn()?;
            let mut cfg = client.config()?;
            match action {
                TopbarAction::List => {
                    for w in TopBarWidget::all() {
                        let shown = cfg.top_bar.widgets.contains(w);
                        println!(
                            "{:<14} {:<22} {}",
                            w.id(),
                            w.label(),
                            if shown { "[shown]" } else { "[hidden]" }
                        );
                    }
                }
                TopbarAction::Show { id } => {
                    let Some(w) = TopBarWidget::from_id(&id) else {
                        anyhow::bail!("Unknown topbar widget '{id}'. Run `kairo topbar list`.");
                    };
                    if !cfg.top_bar.widgets.contains(&w) {
                        cfg.top_bar.widgets.push(w);
                    }
                    cfg.set_enabled(w.required_feature(), true);
                    client.save_config(&cfg)?;
                    println!("Shown on top bar: {}", w.id());
                }
                TopbarAction::Hide { id } => {
                    let Some(w) = TopBarWidget::from_id(&id) else {
                        anyhow::bail!("Unknown topbar widget '{id}'. Run `kairo topbar list`.");
                    };
                    cfg.top_bar.widgets.retain(|item| *item != w);
                    client.save_config(&cfg)?;
                    println!("Hidden from top bar: {}", w.id());
                }
            }
        }
    }
    Ok(())
}

/// Centres a page's content and caps its width so cards don't stretch edge-to-edge
/// on wide or maximized windows. Pages that already clamp themselves are left alone.
fn clamp_page_width(root: &gtk4::Widget) {
    let Some(sw) = root.downcast_ref::<gtk4::ScrolledWindow>() else {
        return;
    };
    let Some(viewport) = sw.child().and_downcast::<gtk4::Viewport>() else {
        return;
    };
    let Some(inner) = viewport.child() else {
        return;
    };
    if inner.is::<adw::Clamp>() {
        return;
    }
    viewport.set_child(None::<&gtk4::Widget>);
    let clamp = adw::Clamp::builder()
        .maximum_size(1180)
        .tightening_threshold(900)
        .child(&inner)
        .build();
    viewport.set_child(Some(&clamp));
}

struct PageInfo {
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    icons: &'static [&'static str],
}

const PAGES: [PageInfo; 8] = [
    PageInfo {
        id: "system",
        title: "System",
        subtitle: "Live hardware telemetry",
        icons: &[
            "utilities-system-monitor-symbolic",
            "org.gnome.SystemMonitor-symbolic",
            "kairo-cpu-symbolic",
        ],
    },
    PageInfo {
        id: "ai",
        title: "AI Usage",
        subtitle: "Claude Code tokens and estimated cost",
        icons: &["kairo-ai-symbolic", "starred-symbolic"],
    },
    PageInfo {
        id: "clipboard",
        title: "Clipboard",
        subtitle: "History, pins and URL cleaning",
        icons: &["edit-paste-symbolic", "kairo-clipboard-symbolic"],
    },
    PageInfo {
        id: "mixer",
        title: "Sound",
        subtitle: "Per-app volume, devices and microphone",
        icons: &["audio-volume-high-symbolic", "audio-speakers-symbolic"],
    },
    PageInfo {
        id: "energy",
        title: "Energy & Display",
        subtitle: "Keep awake, brightness and quick toggles",
        icons: &["display-brightness-symbolic", "weather-clear-symbolic"],
    },
    PageInfo {
        id: "tools",
        title: "Tools",
        subtitle: "Snippets, scratchpad, color picker and cleaner",
        icons: &[
            "applications-utilities-symbolic",
            "preferences-other-symbolic",
        ],
    },
    PageInfo {
        id: "topbar",
        title: "Top Bar",
        subtitle: "Indicators shown in your panel",
        icons: &[
            "preferences-desktop-display-symbolic",
            "video-display-symbolic",
        ],
    },
    PageInfo {
        id: "settings",
        title: "Features",
        subtitle: "Enable only what you use",
        icons: &["emblem-system-symbolic", "preferences-system-symbolic"],
    },
];

fn build_main_window(app: &adw::Application, initial_tab: &str) -> Option<gtk4::Stack> {
    let provider = CssProvider::new();
    provider.load_from_string(include_str!("style.css"));
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let icon_theme = gtk4::IconTheme::for_display(&display);
        let data_dir = glib::user_data_dir();
        icon_theme.add_search_path(data_dir.join("kairo/icon-theme/hicolor"));
        icon_theme.add_search_path(data_dir.join("icons"));
        // Running from a source checkout: use the bundled symbolic icons directly.
        let dev_icons = std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/icons/status"
        ));
        if dev_icons.is_dir() {
            icon_theme.add_search_path(dev_icons);
        }
    }

    let client = match KairoClient::connect_or_spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Failed to connect to kairo-daemon: {e}");
            return None;
        }
    };

    let toast_overlay = adw::ToastOverlay::new();
    let stack = gtk4::Stack::builder()
        .transition_type(gtk4::StackTransitionType::None)
        .vexpand(true)
        .hexpand(true)
        .build();

    let system_tab = SystemTab::new(client.clone(), toast_overlay.clone());
    let ai_tab = views::ai_tab::AiTab::new(client.clone(), toast_overlay.clone());
    let clipboard_tab = ClipboardTab::new(client.clone(), toast_overlay.clone());
    let mixer_tab = MixerTab::new(client.clone(), toast_overlay.clone());
    let energy_tab = EnergyTab::new(client.clone(), toast_overlay.clone());
    let tools_tab = ToolsTab::new(client.clone(), toast_overlay.clone());
    let topbar_tab = TopBarTab::new(client.clone(), toast_overlay.clone());
    let settings_tab = SettingsTab::new(client.clone(), toast_overlay.clone());

    let roots: [&gtk4::Widget; 8] = [
        system_tab.root.upcast_ref(),
        ai_tab.root.upcast_ref(),
        clipboard_tab.root.upcast_ref(),
        mixer_tab.root.upcast_ref(),
        energy_tab.root.upcast_ref(),
        tools_tab.root.upcast_ref(),
        topbar_tab.root.upcast_ref(),
        settings_tab.root.upcast_ref(),
    ];
    for (page, root) in PAGES.iter().zip(roots) {
        clamp_page_width(root);
        stack.add_titled(root, Some(page.id), page.title);
    }

    // ── Sidebar navigation ────────────────────────────────────────────────────
    let sidebar_list = gtk4::ListBox::builder()
        .selection_mode(gtk4::SelectionMode::Browse)
        .css_classes(["navigation-sidebar"])
        .build();
    for page in PAGES {
        let row_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(12)
            .margin_top(2)
            .margin_bottom(2)
            .build();
        row_box.append(&gtk4::Image::from_icon_name(views::widgets::themed_icon(
            page.icons,
        )));
        row_box.append(
            &gtk4::Label::builder()
                .label(page.title)
                .xalign(0.0)
                .hexpand(true)
                .build(),
        );
        let row = gtk4::ListBoxRow::builder().child(&row_box).build();
        row.set_widget_name(page.id);
        sidebar_list.append(&row);
    }
    sidebar_list.set_header_func(|row, _before| {
        let section = match row.index() {
            0 => Some("Monitor"),
            2 => Some("Utilities"),
            6 => Some("Preferences"),
            _ => None,
        };
        row.set_header(
            section
                .map(|s| {
                    gtk4::Label::builder()
                        .label(s)
                        .xalign(0.0)
                        .css_classes(["kairo-sidebar-section"])
                        .build()
                })
                .as_ref(),
        );
    });

    let sidebar_scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vexpand(true)
        .child(&sidebar_list)
        .build();
    let status_label = gtk4::Label::builder()
        .label("Connected to kairo-daemon")
        .xalign(0.0)
        .ellipsize(gtk4::pango::EllipsizeMode::End)
        .css_classes(["caption", "dim-label"])
        .build();
    let status_dot = gtk4::Box::builder()
        .css_classes(["kairo-status-dot"])
        .valign(gtk4::Align::Center)
        .build();
    let status_row = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .margin_start(18)
        .margin_end(12)
        .margin_top(10)
        .margin_bottom(12)
        .build();
    status_row.append(&status_dot);
    status_row.append(&status_label);

    let sidebar_header = adw::HeaderBar::builder()
        .title_widget(&adw::WindowTitle::new("Kairo", ""))
        .show_end_title_buttons(false)
        .build();
    let sidebar_view = adw::ToolbarView::new();
    sidebar_view.add_top_bar(&sidebar_header);
    sidebar_view.set_content(Some(&sidebar_scroll));
    sidebar_view.add_bottom_bar(&status_row);
    let sidebar_page = adw::NavigationPage::builder()
        .title("Kairo")
        .child(&sidebar_view)
        .build();

    // ── Content ───────────────────────────────────────────────────────────────
    let content_title = adw::WindowTitle::new("", "");
    let content_header = adw::HeaderBar::builder()
        .title_widget(&content_title)
        .show_start_title_buttons(false)
        .build();
    let content_view = adw::ToolbarView::new();
    content_view.add_top_bar(&content_header);
    content_view.set_content(Some(&stack));
    let content_page = adw::NavigationPage::builder()
        .title("System")
        .child(&content_view)
        .build();

    let split = adw::NavigationSplitView::builder()
        .sidebar(&sidebar_page)
        .content(&content_page)
        .min_sidebar_width(210.0)
        .max_sidebar_width(250.0)
        .sidebar_width_fraction(0.22)
        .build();

    toast_overlay.set_child(Some(&split));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Kairo")
        .icon_name(APP_ID)
        .default_width(1080)
        .default_height(760)
        .width_request(760)
        .height_request(520)
        .content(&toast_overlay)
        .build();

    // Keep sidebar selection, header title and stack page in sync.
    let stack_sel = stack.clone();
    sidebar_list.connect_row_selected(move |_, row| {
        if let Some(row) = row {
            let id = row.widget_name();
            if stack_sel.visible_child_name().as_deref() != Some(id.as_str()) {
                stack_sel.set_visible_child_name(&id);
            }
        }
    });
    let sync_header = {
        let list = sidebar_list.clone();
        let title = content_title.clone();
        let page = content_page.clone();
        move |st: &gtk4::Stack| {
            let Some(name) = st.visible_child_name() else {
                return;
            };
            if let Some(idx) = PAGES.iter().position(|p| p.id == name.as_str()) {
                let info = &PAGES[idx];
                title.set_title(info.title);
                title.set_subtitle(info.subtitle);
                adw::prelude::NavigationPageExt::set_title(&page, info.title);
                if let Some(row) = list.row_at_index(idx as i32)
                    && !row.is_selected()
                {
                    list.select_row(Some(&row));
                }
            }
        }
    };
    let target = if stack.child_by_name(initial_tab).is_some() {
        initial_tab
    } else {
        "system"
    };
    stack.set_visible_child_name(target);
    sync_header(&stack);
    stack.connect_visible_child_name_notify(sync_header);

    // Immediate initial refresh
    let cfg_cache: Rc<RefCell<Option<kairo_core::config::KairoConfig>>> =
        Rc::new(RefCell::new(client.config().ok()));
    if let (Ok(snap), Some(cfg)) = (client.snapshot(), cfg_cache.borrow().as_ref()) {
        system_tab.update(&snap, cfg);
        energy_tab.update_keep_awake(&snap.keep_awake);
        clipboard_tab.set_private_ui(snap.clipboard_private);
        topbar_tab.update_live(&snap, cfg);
        if target == "ai" {
            ai_tab.refresh(Some(cfg));
        }
    }

    // Periodic UI refresh ONLY while the control window is open. Config rarely
    // changes, so it is re-fetched every few ticks instead of on every tick.
    let c_timer = client.clone();
    let sys_t = system_tab.clone();
    let ene_t = energy_tab.clone();
    let clip_t = clipboard_tab.clone();
    let topbar_t = topbar_tab.clone();
    let ai_t = ai_tab.clone();
    let stack_t = stack.clone();
    let win_weak = window.downgrade();
    let tick = Rc::new(std::cell::Cell::new(0u32));
    let status_t = status_label.clone();
    let dot_t = status_dot.clone();

    glib::timeout_add_local(Duration::from_millis(1000), move || {
        let Some(win) = win_weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if !win.is_visible() {
            return glib::ControlFlow::Continue;
        }
        let n = tick.get().wrapping_add(1);
        tick.set(n);
        if (n.is_multiple_of(5) || cfg_cache.borrow().is_none())
            && let Ok(cfg) = c_timer.config()
        {
            *cfg_cache.borrow_mut() = Some(cfg);
        }
        let cfg_ref = cfg_cache.borrow();
        let Some(cfg) = cfg_ref.as_ref() else {
            return glib::ControlFlow::Continue;
        };
        match c_timer.snapshot() {
            Ok(snap) => {
                dot_t.remove_css_class("offline");
                status_t.set_text(&format!(
                    "Live · refreshing every {:.1} s",
                    cfg.top_bar.refresh_interval_ms as f32 / 1000.0
                ));
                match stack_t.visible_child_name().as_deref() {
                    Some("system") => sys_t.update(&snap, cfg),
                    Some("energy") => ene_t.update_keep_awake(&snap.keep_awake),
                    Some("clipboard") => clip_t.set_private_ui(snap.clipboard_private),
                    Some("topbar") => topbar_t.update_live(&snap, cfg),
                    Some("ai") => ai_t.refresh(Some(cfg)),
                    _ => {}
                }
            }
            Err(_) => {
                dot_t.add_css_class("offline");
                status_t.set_text("Daemon not responding");
            }
        }
        glib::ControlFlow::Continue
    });

    let clip_switch = clipboard_tab.clone();
    let mix_switch = mixer_tab.clone();
    let tools_switch = tools_tab.clone();
    let topbar_switch = topbar_tab.clone();
    let settings_switch = settings_tab.clone();
    let sys_switch = system_tab.clone();
    let ai_switch = ai_tab.clone();
    stack.connect_visible_child_name_notify(move |st| match st.visible_child_name().as_deref() {
        Some("system") => sys_switch.refresh_processes_and_ports(),
        Some("ai") => ai_switch.refresh(None),
        Some("clipboard") => clip_switch.reload(),
        Some("mixer") => mix_switch.reload(),
        Some("tools") => {
            tools_switch.reload_snippets();
            tools_switch.reload_cleaner();
        }
        Some("topbar") => topbar_switch.reload(),
        Some("settings") => settings_switch.reload(),
        _ => {}
    });

    window.present();
    Some(stack)
}
