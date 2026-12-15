// SPDX-License-Identifier: GPL-3.0-or-later

use crate::dbus_client::KairoClient;
use crate::views::system_tab::clear_box;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Label, Orientation, ScrolledWindow, SpinButton};
use kairo_core::config::{NetUnit, TempUnit, TopBarMode, TopBarWidget};
use kairo_core::features::{FeatureGroup, FeaturePreset};
use libadwaita as adw;
use libadwaita::prelude::*;

#[derive(Clone)]
pub struct SettingsTab {
    pub root: ScrolledWindow,
    client: KairoClient,
    features_box: GtkBox,
    topbar_box: GtkBox,
    caps_box: GtkBox,
    toast: adw::ToastOverlay,
}

impl SettingsTab {
    pub fn new(client: KairoClient, toast: adw::ToastOverlay) -> Self {
        let content = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(16)
            .margin_top(12)
            .margin_bottom(18)
            .margin_start(14)
            .margin_end(14)
            .build();

        // Presets Bar
        let preset_card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(8)
            .css_classes(["kairo-card"])
            .build();
        preset_card.append(
            &Label::builder()
                .label("Modular Features Hub — Enable Only What You Use")
                .halign(Align::Start)
                .css_classes(["heading"])
                .build(),
        );
        preset_card.append(
            &Label::builder()
                .label("Disabled modules completely stop background polling and listeners while keeping your saved preferences.")
                .halign(Align::Start)
                .wrap(true)
                .css_classes(["caption", "dim-label"])
                .build(),
        );

        let preset_btns = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .build();
        for preset in [
            FeaturePreset::EssentialsTopBar,
            FeaturePreset::Developer,
            FeaturePreset::FullSuite,
            FeaturePreset::Minimal,
        ] {
            let b = Button::with_label(preset.title());
            let pid = preset.id().to_string();
            let c = client.clone();
            let t = toast.clone();
            let features_ref = preset_btns.clone();
            let _ = features_ref;
            preset_btns.append(&b);
            // Connected after `this` creation below using dataset or reload
            b.set_widget_name(&pid);
            let _ = (c, t);
        }
        preset_card.append(&preset_btns);
        content.append(&preset_card);

        let features_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(14)
            .build();
        content.append(&features_box);

        let topbar_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(10)
            .build();
        content.append(&topbar_box);

        let caps_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(10)
            .build();
        content.append(&caps_box);

        let root = ScrolledWindow::builder()
            .vexpand(true)
            .child(&content)
            .build();

        let this = Self {
            root,
            client,
            features_box,
            topbar_box,
            caps_box,
            toast,
        };

        let mut child = preset_btns.first_child();
        while let Some(w) = child {
            let next = w.next_sibling();
            if let Ok(btn) = w.downcast::<Button>() {
                let pid = btn.widget_name().to_string();
                let s = this.clone();
                btn.connect_clicked(move |_| {
                    if s.client.apply_preset(&pid).is_ok() {
                        s.toast
                            .add_toast(adw::Toast::new(&format!("Applied preset: {pid}")));
                        s.reload();
                    }
                });
            }
            child = next;
        }

        this.reload();
        this
    }

    pub fn reload(&self) {
        self.reload_features();
        self.reload_topbar_settings();
        self.reload_capabilities();
    }

    fn reload_features(&self) {
        clear_box(&self.features_box);
        let features = self.client.features().unwrap_or_default();

        for group in FeatureGroup::all() {
            let group_key = format!("{group:?}");
            let grp = adw::PreferencesGroup::builder()
                .title(glib::markup_escape_text(group.title()))
                .description(glib::markup_escape_text(group.subtitle()))
                .build();

            for feat in features.iter().filter(|f| f.group == group_key) {
                let subtitle = if feat.top_bar_widget {
                    format!("{} [Top Bar Widget]", feat.summary)
                } else {
                    feat.summary.clone()
                };
                let row = adw::SwitchRow::builder()
                    .title(glib::markup_escape_text(&feat.title))
                    .subtitle(glib::markup_escape_text(&subtitle))
                    .active(feat.enabled)
                    .build();

                let c = self.client.clone();
                let s = self.clone();
                let fid = feat.id.clone();
                let title = feat.title.clone();
                row.connect_active_notify(move |r| {
                    let on = r.is_active();
                    if c.set_feature_enabled(&fid, on).is_ok() {
                        s.toast.add_toast(adw::Toast::new(&format!(
                            "{}: {}",
                            title,
                            if on { "Enabled" } else { "Disabled" }
                        )));
                        s.reload_capabilities();
                    }
                });
                grp.add(&row);
            }
            self.features_box.append(&grp);
        }
    }

    fn reload_topbar_settings(&self) {
        clear_box(&self.topbar_box);
        let Ok(cfg) = self.client.config() else {
            return;
        };

        let grp = adw::PreferencesGroup::builder()
            .title(glib::markup_escape_text("Top Bar & Measurement Units"))
            .description("Choose top-bar presentation mode, refresh interval, and visible widgets.")
            .build();

        // Refresh interval row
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

        // Temperature unit toggle
        let temp_row = adw::SwitchRow::builder()
            .title("Use Fahrenheit (°F)")
            .subtitle("Switch between Celsius (°C) and Fahrenheit (°F).")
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

        // Network bits/sec toggle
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

        // Filter virtual network interfaces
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

        // Tray-only vs Auto GNOME mode
        let tray_row = adw::SwitchRow::builder()
            .title("Always Show Top-Bar Metrics in Tray Indicator")
            .subtitle("Useful on KDE, XFCE, or Waybar when the GNOME Bridge Extension is off.")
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

        self.topbar_box.append(&grp);

        // Visible Top-Bar Widgets group
        let widget_grp = adw::PreferencesGroup::builder()
            .title("Top-Bar Widget Visibility")
            .description("Pick which readouts appear in the top bar.")
            .build();
        let all_widgets = [
            TopBarWidget::Cpu,
            TopBarWidget::Memory,
            TopBarWidget::Temperature,
            TopBarWidget::NetworkDown,
            TopBarWidget::NetworkUp,
            TopBarWidget::Disk,
            TopBarWidget::Battery,
            TopBarWidget::KeepAwake,
            TopBarWidget::MicMute,
            TopBarWidget::Clipboard,
        ];
        for w in all_widgets {
            let active = cfg.top_bar.widgets.contains(&w);
            let row = adw::SwitchRow::builder()
                .title(w.label())
                .active(active)
                .build();
            let c_w = self.client.clone();
            row.connect_active_notify(move |r| {
                if let Ok(mut latest) = c_w.config() {
                    if r.is_active() {
                        if !latest.top_bar.widgets.contains(&w) {
                            latest.top_bar.widgets.push(w);
                        }
                    } else {
                        latest.top_bar.widgets.retain(|item| *item != w);
                    }
                    let _ = c_w.save_config(&latest);
                }
            });
            widget_grp.add(&row);
        }
        self.topbar_box.append(&widget_grp);
    }

    fn reload_capabilities(&self) {
        clear_box(&self.caps_box);
        let caps = self.client.capabilities().unwrap_or_default();
        let grp = adw::PreferencesGroup::builder()
            .title(glib::markup_escape_text("Permissions & Privacy Transparency"))
            .description("Local-first: zero accounts, zero analytics. Below are the exact Linux interfaces Kairo uses.")
            .build();

        for cap in caps {
            let used = if cap.used_by.is_empty() {
                "Unused (no enabled feature requires this)".to_string()
            } else {
                format!("Used by: {}", cap.used_by.join(", "))
            };
            let status_txt = if cap.available {
                "Ready"
            } else {
                "Unavailable"
            };
            let sub = format!("{} · {} [{}]", cap.description, used, cap.detail);
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&cap.title))
                .subtitle(glib::markup_escape_text(&sub))
                .build();
            let badge = Label::builder()
                .label(status_txt)
                .valign(Align::Center)
                .css_classes([
                    "kairo-badge",
                    if cap.available {
                        "kairo-badge-ok"
                    } else {
                        "kairo-badge-warn"
                    },
                ])
                .build();
            row.add_suffix(&badge);
            grp.add(&row);
        }
        self.caps_box.append(&grp);
    }
}
