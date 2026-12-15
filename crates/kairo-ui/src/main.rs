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

    let stack_ref: Rc<RefCell<Option<adw::ViewStack>>> = Rc::new(RefCell::new(None));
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

fn build_main_window(app: &adw::Application, initial_tab: &str) -> Option<adw::ViewStack> {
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
    }

    let client = match KairoClient::connect_or_spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Failed to connect to kairo-daemon: {e}");
            return None;
        }
    };

    let toast_overlay = adw::ToastOverlay::new();
    let stack = adw::ViewStack::new();

    let system_tab = SystemTab::new(client.clone(), toast_overlay.clone());
    let clipboard_tab = ClipboardTab::new(client.clone(), toast_overlay.clone());
    let mixer_tab = MixerTab::new(client.clone(), toast_overlay.clone());
    let energy_tab = EnergyTab::new(client.clone(), toast_overlay.clone());
    let tools_tab = ToolsTab::new(client.clone(), toast_overlay.clone());
    let topbar_tab = TopBarTab::new(client.clone(), toast_overlay.clone());
    let settings_tab = SettingsTab::new(client.clone(), toast_overlay.clone());

    stack.add_titled_with_icon(
        &system_tab.root,
        Some("system"),
        "System",
        "utilities-system-monitor-symbolic",
    );
    stack.add_titled_with_icon(
        &clipboard_tab.root,
        Some("clipboard"),
        "Clipboard",
        "edit-paste-symbolic",
    );
    stack.add_titled_with_icon(
        &mixer_tab.root,
        Some("mixer"),
        "Mixer",
        "audio-volume-high-symbolic",
    );
    stack.add_titled_with_icon(
        &energy_tab.root,
        Some("energy"),
        "Energy",
        "display-brightness-symbolic",
    );
    stack.add_titled_with_icon(
        &tools_tab.root,
        Some("tools"),
        "Tools",
        "applications-utilities-symbolic",
    );
    stack.add_titled_with_icon(
        &topbar_tab.root,
        Some("topbar"),
        "Top Bar",
        "preferences-desktop-display-symbolic",
    );
    stack.add_titled_with_icon(
        &settings_tab.root,
        Some("settings"),
        "Features",
        "emblem-system-symbolic",
    );

    if stack.child_by_name(initial_tab).is_some() {
        stack.set_visible_child_name(initial_tab);
    }

    let switcher = adw::ViewSwitcher::builder()
        .stack(&stack)
        .policy(adw::ViewSwitcherPolicy::Wide)
        .build();

    let header = adw::HeaderBar::builder().title_widget(&switcher).build();

    let outer = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .build();
    outer.append(&header);
    outer.append(&stack);

    toast_overlay.set_child(Some(&outer));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Kairo")
        .icon_name(APP_ID)
        .default_width(860)
        .default_height(640)
        .content(&toast_overlay)
        .build();

    // Immediate initial refresh
    if let (Ok(snap), Ok(cfg)) = (client.snapshot(), client.config()) {
        system_tab.update(&snap, &cfg);
        energy_tab.update_keep_awake(&snap.keep_awake);
        clipboard_tab.set_private_ui(snap.clipboard_private);
        topbar_tab.update_live(&snap, &cfg);
    }

    // Periodic UI refresh ONLY while the control window is open
    let c_timer = client.clone();
    let sys_t = system_tab.clone();
    let ene_t = energy_tab.clone();
    let clip_t = clipboard_tab.clone();
    let topbar_t = topbar_tab.clone();
    let stack_t = stack.clone();
    let win_weak = window.downgrade();

    glib::timeout_add_local(Duration::from_millis(1200), move || {
        if win_weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        if let (Ok(snap), Ok(cfg)) = (c_timer.snapshot(), c_timer.config()) {
            let visible = stack_t.visible_child_name();
            if visible.as_deref() == Some("system") {
                sys_t.update(&snap, &cfg);
            } else if visible.as_deref() == Some("energy") {
                ene_t.update_keep_awake(&snap.keep_awake);
            } else if visible.as_deref() == Some("clipboard") {
                clip_t.set_private_ui(snap.clipboard_private);
            } else if visible.as_deref() == Some("topbar") {
                topbar_t.update_live(&snap, &cfg);
            }
        }
        glib::ControlFlow::Continue
    });

    let clip_switch = clipboard_tab.clone();
    let mix_switch = mixer_tab.clone();
    let tools_switch = tools_tab.clone();
    let topbar_switch = topbar_tab.clone();
    let settings_switch = settings_tab.clone();
    stack.connect_visible_child_name_notify(move |st| match st.visible_child_name().as_deref() {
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
