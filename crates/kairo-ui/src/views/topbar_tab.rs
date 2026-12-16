// SPDX-License-Identifier: GPL-3.0-or-later

use crate::dbus_client::KairoClient;
use crate::views::system_tab::clear_box;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Image, Label, Orientation, ScrolledWindow, SpinButton, Switch,
};
use kairo_core::ai_usage::{format_plan_limits, format_tokens, format_usd};
use kairo_core::config::{KairoConfig, NetUnit, TempUnit, TopBarMode, TopBarWidget};
use kairo_core::metrics::{TelemetrySnapshot, format_bytes, format_rate, format_temp};
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
pub struct TopBarTab {
    pub root: ScrolledWindow,
    client: KairoClient,
    preview_box: GtkBox,
    items_box: GtkBox,
    units_box: GtkBox,
    toast: adw::ToastOverlay,
    last_snap: Rc<RefCell<Option<TelemetrySnapshot>>>,
    preview_slots: Rc<RefCell<Vec<(TopBarWidget, Image, Label)>>>,
    row_slots: Rc<RefCell<Vec<(TopBarWidget, Image, Label)>>>,
}

impl TopBarTab {
    pub fn new(client: KairoClient, toast: adw::ToastOverlay) -> Self {
        let content = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(14)
            .margin_top(12)
            .margin_bottom(18)
            .margin_start(14)
            .margin_end(14)
            .build();

        // Live Preview + Quick Presets Card
        let preview_card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(10)
            .css_classes(["kairo-card"])
            .build();
        preview_card.append(
            &Label::builder()
                .label("Top Bar Configuration — Choose & Order Live Items")
                .halign(Align::Start)
                .css_classes(["heading"])
                .build(),
        );
        preview_card.append(
            &Label::builder()
                .label("Toggle which icons and live readouts appear on your top bar, or reorder them with ▲ / ▼.")
                .halign(Align::Start)
                .wrap(true)
                .css_classes(["caption", "dim-label"])
                .build(),
        );

        let preview_box = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(6)
            .margin_top(2)
            .margin_bottom(4)
            .build();
        let preview_scroll = ScrolledWindow::builder()
            .vscrollbar_policy(gtk4::PolicyType::Never)
            .child(&preview_box)
            .build();
        preview_card.append(&preview_scroll);

        let presets_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .build();

        let presets: &[(&str, &[TopBarWidget])] = &[
            (
                "Stats + Clipboard",
                &[
                    TopBarWidget::Cpu,
                    TopBarWidget::Memory,
                    TopBarWidget::Temperature,
                    TopBarWidget::NetworkDown,
                    TopBarWidget::NetworkUp,
                    TopBarWidget::Disk,
                    TopBarWidget::Clipboard,
                ],
            ),
            (
                "Stats Only",
                &[
                    TopBarWidget::Cpu,
                    TopBarWidget::Memory,
                    TopBarWidget::Temperature,
                    TopBarWidget::NetworkDown,
                    TopBarWidget::NetworkUp,
                    TopBarWidget::Disk,
                ],
            ),
            (
                "Minimal (CPU · RAM · Temp)",
                &[
                    TopBarWidget::Cpu,
                    TopBarWidget::Memory,
                    TopBarWidget::Temperature,
                ],
            ),
            ("All Items", TopBarWidget::all()),
        ];

        for (idx, (label, _)) in presets.iter().enumerate() {
            let btn = Button::with_label(label);
            btn.set_widget_name(&idx.to_string());
            presets_row.append(&btn);
        }
        preview_card.append(&presets_row);
        content.append(&preview_card);

        let items_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(10)
            .build();
        content.append(&items_box);

        let units_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(10)
            .build();
        content.append(&units_box);

        let root = ScrolledWindow::builder()
            .vexpand(true)
            .child(&content)
            .build();

        let this = Self {
            root,
            client,
            preview_box,
            items_box,
            units_box,
            toast,
            last_snap: Rc::new(RefCell::new(None)),
            preview_slots: Rc::new(RefCell::new(Vec::new())),
            row_slots: Rc::new(RefCell::new(Vec::new())),
        };

        let mut child = presets_row.first_child();
        while let Some(w) = child {
            let next = w.next_sibling();
            if let Ok(btn) = w.downcast::<Button>()
                && let Ok(idx) = btn.widget_name().parse::<usize>()
                && let Some((title, list)) = presets.get(idx)
            {
                let this_c = this.clone();
                let items: Vec<TopBarWidget> = list.to_vec();
                let title_str = (*title).to_string();
                btn.connect_clicked(move |_| {
                    if let Ok(mut cfg) = this_c.client.config() {
                        cfg.top_bar.widgets = items.clone();
                        for w_item in &items {
                            cfg.set_enabled(w_item.required_feature(), true);
                        }
                        if this_c.client.save_config(&cfg).unwrap_or(false) {
                            this_c
                                .toast
                                .add_toast(adw::Toast::new(&format!("Applied: {title_str}")));
                            this_c.reload();
                        }
                    }
                });
            }
            child = next;
        }

        this.reload();
        this
    }

    pub fn reload(&self) {
        let Ok(cfg) = self.client.config() else {
            return;
        };
        if let Ok(snap) = self.client.snapshot() {
            *self.last_snap.borrow_mut() = Some(snap);
        }
        self.render_preview(&cfg);
        self.render_items(&cfg);
        self.render_units(&cfg);
    }

    pub fn update_live(&self, snap: &TelemetrySnapshot, cfg: &KairoConfig) {
        *self.last_snap.borrow_mut() = Some(snap.clone());
        for (w, img, lbl) in self.preview_slots.borrow().iter() {
            img.set_icon_name(Some(live_widget_icon(*w, Some(snap))));
            lbl.set_text(&live_widget_chip_text(*w, Some(snap), cfg));
        }
        for (w, img, lbl) in self.row_slots.borrow().iter() {
            img.set_icon_name(Some(live_widget_icon(*w, Some(snap))));
            lbl.set_text(&live_widget_row_text(*w, Some(snap), cfg));
        }
    }

    fn render_preview(&self, cfg: &KairoConfig) {
        clear_box(&self.preview_box);
        self.preview_slots.borrow_mut().clear();
        if cfg.top_bar.widgets.is_empty() {
            let badge = Label::builder()
                .label("No widgets selected — Kairo Hub fallback icon active")
                .css_classes(["kairo-badge", "kairo-badge-warn"])
                .build();
            self.preview_box.append(&badge);
            return;
        }

        let snap_ref = self.last_snap.borrow();
        let snap = snap_ref.as_ref();
        for &w in &cfg.top_bar.widgets {
            let chip_box = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(5)
                .css_classes(["kairo-badge"])
                .build();
            let img = Image::from_icon_name(live_widget_icon(w, snap));
            img.set_pixel_size(14);
            let lbl = Label::builder()
                .label(live_widget_chip_text(w, snap, cfg))
                .build();
            chip_box.append(&img);
            chip_box.append(&lbl);
            self.preview_box.append(&chip_box);
            self.preview_slots.borrow_mut().push((w, img, lbl));
        }
    }

    fn render_items(&self, cfg: &KairoConfig) {
        clear_box(&self.items_box);
        self.row_slots.borrow_mut().clear();
        let grp = adw::PreferencesGroup::builder()
            .title("Top-Bar Items (Shown Left-to-Right)")
            .description(
                "Active items appear first in your exact order with their icon and live value.",
            )
            .build();

        let visible = &cfg.top_bar.widgets;
        for (pos, &widget) in visible.iter().enumerate() {
            let row = self.build_item_row(widget, true, pos, visible.len(), cfg);
            grp.add(&row);
        }
        for &widget in TopBarWidget::all() {
            if !visible.contains(&widget) {
                let row = self.build_item_row(widget, false, 0, visible.len(), cfg);
                grp.add(&row);
            }
        }

        self.items_box.append(&grp);
    }

    fn build_item_row(
        &self,
        widget: TopBarWidget,
        active: bool,
        pos: usize,
        visible_len: usize,
        cfg: &KairoConfig,
    ) -> adw::ActionRow {
        let snap_ref = self.last_snap.borrow();
        let snap = snap_ref.as_ref();

        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(widget.label()))
            .subtitle(glib::markup_escape_text(widget.description()))
            .build();

        let prefix_icon = Image::from_icon_name(live_widget_icon(widget, snap));
        prefix_icon.set_pixel_size(18);
        prefix_icon.set_valign(Align::Center);
        row.add_prefix(&prefix_icon);

        let val_badge = Label::builder()
            .label(live_widget_row_text(widget, snap, cfg))
            .valign(Align::Center)
            .css_classes(["kairo-badge"])
            .build();
        row.add_suffix(&val_badge);
        self.row_slots
            .borrow_mut()
            .push((widget, prefix_icon, val_badge));

        if active {
            let up_btn = Button::with_label("▲");
            up_btn.add_css_class("flat");
            up_btn.set_valign(Align::Center);
            up_btn.set_sensitive(pos > 0);
            let this_up = self.clone();
            up_btn.connect_clicked(move |_| {
                if let Ok(mut cfg) = this_up.client.config()
                    && pos > 0
                    && pos < cfg.top_bar.widgets.len()
                {
                    cfg.top_bar.widgets.swap(pos, pos - 1);
                    if this_up.client.save_config(&cfg).unwrap_or(false) {
                        this_up.reload();
                    }
                }
            });

            let down_btn = Button::with_label("▼");
            down_btn.add_css_class("flat");
            down_btn.set_valign(Align::Center);
            down_btn.set_sensitive(pos + 1 < visible_len);
            let this_dn = self.clone();
            down_btn.connect_clicked(move |_| {
                if let Ok(mut cfg) = this_dn.client.config()
                    && pos + 1 < cfg.top_bar.widgets.len()
                {
                    cfg.top_bar.widgets.swap(pos, pos + 1);
                    if this_dn.client.save_config(&cfg).unwrap_or(false) {
                        this_dn.reload();
                    }
                }
            });

            row.add_suffix(&up_btn);
            row.add_suffix(&down_btn);
        }

        let switch = Switch::builder()
            .active(active)
            .valign(Align::Center)
            .build();
        let this_sw = self.clone();
        switch.connect_state_set(move |_sw, next_state| {
            if let Ok(mut cfg) = this_sw.client.config() {
                if next_state {
                    if !cfg.top_bar.widgets.contains(&widget) {
                        cfg.top_bar.widgets.push(widget);
                    }
                    cfg.set_enabled(widget.required_feature(), true);
                } else {
                    cfg.top_bar.widgets.retain(|w| *w != widget);
                }
                if this_sw.client.save_config(&cfg).unwrap_or(false) {
                    this_sw.toast.add_toast(adw::Toast::new(&format!(
                        "{}: {}",
                        widget.label(),
                        if next_state {
                            "Shown on Top Bar"
                        } else {
                            "Hidden from Top Bar"
                        }
                    )));
                    this_sw.reload();
                }
            }
            glib::Propagation::Proceed
        });
        row.add_suffix(&switch);
        row
    }

    fn render_units(&self, cfg: &KairoConfig) {
        clear_box(&self.units_box);
        let grp = adw::PreferencesGroup::builder()
            .title(glib::markup_escape_text("Refresh Rate & Display Units"))
            .description("Customize sampling interval, units, and interface filtering.")
            .build();

        let interval_row = adw::ActionRow::builder()
            .title("Telemetry Refresh Interval (ms)")
            .subtitle("Higher intervals reduce background CPU wakeups even further.")
            .build();
        let spin = SpinButton::with_range(500.0, 10000.0, 500.0);
        spin.set_value(cfg.top_bar.refresh_interval_ms as f64);
        spin.set_valign(Align::Center);
        let c_spin = self.client.clone();
        let t_spin = self.toast.clone();
        spin.connect_value_changed(move |sb| {
            if let Ok(mut latest) = c_spin.config() {
                latest.top_bar.refresh_interval_ms = sb.value() as u64;
                if c_spin.save_config(&latest).unwrap_or(false) {
                    t_spin.add_toast(adw::Toast::new("Saved refresh interval"));
                }
            }
        });
        interval_row.add_suffix(&spin);
        grp.add(&interval_row);

        let temp_row = adw::SwitchRow::builder()
            .title(glib::markup_escape_text("Use Fahrenheit (°F)"))
            .subtitle(glib::markup_escape_text(
                "Switch between Celsius (°C) and Fahrenheit (°F).",
            ))
            .active(cfg.monitor.temp_unit == TempUnit::Fahrenheit)
            .build();
        let c_temp = self.client.clone();
        temp_row.connect_active_notify(move |r| {
            if let Ok(mut latest) = c_temp.config() {
                latest.monitor.temp_unit = if r.is_active() {
                    TempUnit::Fahrenheit
                } else {
                    TempUnit::Celsius
                };
                let _ = c_temp.save_config(&latest);
            }
        });
        grp.add(&temp_row);

        let net_row = adw::SwitchRow::builder()
            .title("Show Network Speed in Bits (bps / Mbps)")
            .subtitle("Off uses Bytes/sec (B/s, KB/s, MB/s).")
            .active(cfg.monitor.network_unit == NetUnit::BitsPerSec)
            .build();
        let c_net = self.client.clone();
        net_row.connect_active_notify(move |r| {
            if let Ok(mut latest) = c_net.config() {
                latest.monitor.network_unit = if r.is_active() {
                    NetUnit::BitsPerSec
                } else {
                    NetUnit::BytesPerSec
                };
                let _ = c_net.save_config(&latest);
            }
        });
        grp.add(&net_row);

        let virt_row = adw::SwitchRow::builder()
            .title("Filter Virtual Network Interfaces")
            .subtitle("Hide loopback, Docker, veth, and bridge interfaces from top-bar totals.")
            .active(cfg.monitor.network_filter_virtual)
            .build();
        let c_virt = self.client.clone();
        virt_row.connect_active_notify(move |r| {
            if let Ok(mut latest) = c_virt.config() {
                latest.monitor.network_filter_virtual = r.is_active();
                let _ = c_virt.save_config(&latest);
            }
        });
        grp.add(&virt_row);

        let tray_row = adw::SwitchRow::builder()
            .title("Always Show Top-Bar Metrics in Tray Indicators")
            .subtitle(
                "Useful on KDE, XFCE, or Ubuntu GNOME when the GNOME Bridge Extension is off.",
            )
            .active(cfg.top_bar.mode == TopBarMode::TrayOnly)
            .build();
        let c_tray = self.client.clone();
        tray_row.connect_active_notify(move |r| {
            if let Ok(mut latest) = c_tray.config() {
                latest.top_bar.mode = if r.is_active() {
                    TopBarMode::TrayOnly
                } else {
                    TopBarMode::Auto
                };
                let _ = c_tray.save_config(&latest);
            }
        });
        grp.add(&tray_row);

        self.units_box.append(&grp);
    }
}

fn live_widget_icon(widget: TopBarWidget, snap: Option<&TelemetrySnapshot>) -> &'static str {
    if widget == TopBarWidget::MicMute && snap.is_some_and(|s| s.mic_muted == Some(true)) {
        return "kairo-mic-muted-symbolic";
    }
    widget.icon_name()
}

fn live_widget_chip_text(
    widget: TopBarWidget,
    snap: Option<&TelemetrySnapshot>,
    cfg: &KairoConfig,
) -> String {
    let Some(s) = snap else {
        return "…".to_string();
    };
    match widget {
        TopBarWidget::Cpu => s
            .cpu
            .as_ref()
            .map(|c| format!("{:.0}%", c.total_pct))
            .unwrap_or_else(|| "Off".to_string()),
        TopBarWidget::Memory => s
            .memory
            .as_ref()
            .map(|m| format!("{:.0}%", m.used_pct))
            .unwrap_or_else(|| "Off".to_string()),
        TopBarWidget::Temperature => s
            .thermals
            .as_ref()
            .and_then(|t| t.primary_celsius)
            .map(|c| format_temp(c, cfg.monitor.temp_unit))
            .unwrap_or_else(|| "N/A".to_string()),
        TopBarWidget::NetworkDown => s
            .network
            .as_ref()
            .map(|n| format_rate(n.rx_bytes_per_sec, cfg.monitor.network_unit))
            .unwrap_or_else(|| "Off".to_string()),
        TopBarWidget::NetworkUp => s
            .network
            .as_ref()
            .map(|n| format_rate(n.tx_bytes_per_sec, cfg.monitor.network_unit))
            .unwrap_or_else(|| "Off".to_string()),
        TopBarWidget::Disk => s
            .disks
            .as_ref()
            .and_then(|d| d.primary_used_pct)
            .map(|pct| format!("{pct:.0}%"))
            .unwrap_or_else(|| "N/A".to_string()),
        TopBarWidget::Battery => s
            .power
            .as_ref()
            .and_then(|p| p.batteries.first())
            .map(|b| format!("{:.0}%", b.capacity_pct))
            .unwrap_or_else(|| "AC".to_string()),
        TopBarWidget::KeepAwake => {
            if s.keep_awake.active {
                s.keep_awake.mode_label.clone()
            } else {
                "Awake Off".to_string()
            }
        }
        TopBarWidget::MicMute => match s.mic_muted {
            Some(true) => "Muted".to_string(),
            Some(false) => "Mic On".to_string(),
            None => "Mic".to_string(),
        },
        TopBarWidget::Clipboard => {
            if s.clipboard_private {
                "Private".to_string()
            } else {
                format!("{} items", s.clipboard_count)
            }
        }
        TopBarWidget::AiUsage => s
            .ai_usage
            .as_ref()
            .map(|a| format_usd(a.today_cost_usd))
            .unwrap_or_else(|| "Off".to_string()),
        TopBarWidget::AiLimits => match s.ai_usage.as_ref() {
            None => "Off".to_string(),
            Some(a) => format_plan_limits(a.five_hour_pct, a.seven_day_pct)
                .unwrap_or_else(|| "No data".to_string()),
        },
    }
}

fn live_widget_row_text(
    widget: TopBarWidget,
    snap: Option<&TelemetrySnapshot>,
    cfg: &KairoConfig,
) -> String {
    let Some(s) = snap else {
        return "Waiting…".to_string();
    };
    match widget {
        TopBarWidget::Cpu => s
            .cpu
            .as_ref()
            .map(|c| {
                let freq = c
                    .freq_mhz
                    .map(|m| format!(" · {:.2} GHz", m as f32 / 1000.0))
                    .unwrap_or_default();
                format!("{:.1}%{freq}", c.total_pct)
            })
            .unwrap_or_else(|| "Disabled".to_string()),
        TopBarWidget::Memory => s
            .memory
            .as_ref()
            .map(|m| format!("{:.0}% · {}", m.used_pct, format_bytes(m.used_bytes)))
            .unwrap_or_else(|| "Disabled".to_string()),
        TopBarWidget::Temperature => s
            .thermals
            .as_ref()
            .and_then(|t| {
                t.primary_celsius.map(|c| {
                    format!(
                        "{} ({})",
                        format_temp(c, cfg.monitor.temp_unit),
                        t.primary_label
                    )
                })
            })
            .unwrap_or_else(|| "N/A".to_string()),
        TopBarWidget::NetworkDown => s
            .network
            .as_ref()
            .map(|n| {
                format!(
                    "↓ {}",
                    format_rate(n.rx_bytes_per_sec, cfg.monitor.network_unit)
                )
            })
            .unwrap_or_else(|| "Disabled".to_string()),
        TopBarWidget::NetworkUp => s
            .network
            .as_ref()
            .map(|n| {
                format!(
                    "↑ {}",
                    format_rate(n.tx_bytes_per_sec, cfg.monitor.network_unit)
                )
            })
            .unwrap_or_else(|| "Disabled".to_string()),
        TopBarWidget::Disk => s
            .disks
            .as_ref()
            .and_then(|d| {
                d.primary_used_pct
                    .map(|pct| format!("{pct:.0}% ({})", d.primary_mount))
            })
            .unwrap_or_else(|| "N/A".to_string()),
        TopBarWidget::Battery => s
            .power
            .as_ref()
            .and_then(|p| p.batteries.first())
            .map(|b| format!("{:.0}% · {}", b.capacity_pct, b.status))
            .unwrap_or_else(|| "No Battery".to_string()),
        TopBarWidget::KeepAwake => {
            if s.keep_awake.active {
                format!("Active ({})", s.keep_awake.mode_label)
            } else {
                "Off".to_string()
            }
        }
        TopBarWidget::MicMute => match s.mic_muted {
            Some(true) => "Muted".to_string(),
            Some(false) => "Active".to_string(),
            None => "Off".to_string(),
        },
        TopBarWidget::Clipboard => {
            if s.clipboard_private {
                format!("{} items · Private", s.clipboard_count)
            } else {
                format!("{} items", s.clipboard_count)
            }
        }
        TopBarWidget::AiUsage => s
            .ai_usage
            .as_ref()
            .map(|a| {
                format!(
                    "{} today · {} tokens",
                    format_usd(a.today_cost_usd),
                    format_tokens(a.today_tokens)
                )
            })
            .unwrap_or_else(|| "Disabled".to_string()),
        TopBarWidget::AiLimits => match s.ai_usage.as_ref() {
            None => "Disabled".to_string(),
            Some(a) => format_plan_limits(a.five_hour_pct, a.seven_day_pct)
                .unwrap_or_else(|| "Needs the Claude desktop app".to_string()),
        },
    }
}
