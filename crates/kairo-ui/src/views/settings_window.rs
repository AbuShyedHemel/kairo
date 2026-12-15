// SPDX-License-Identifier: GPL-3.0-or-later

use crate::dbus_client::KairoClient;
use crate::views::system_tab::clear_box;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Label, Orientation, ScrolledWindow};
use kairo_core::features::{FeatureGroup, FeaturePreset};
use libadwaita as adw;
use libadwaita::prelude::*;

#[derive(Clone)]
pub struct SettingsTab {
    pub root: ScrolledWindow,
    client: KairoClient,
    features_box: GtkBox,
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
                .label("Disabled modules completely stop background polling and listeners while keeping your saved preferences. Use the Top Bar tab to pick which icons appear in your top bar.")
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
            b.set_widget_name(preset.id());
            preset_btns.append(&b);
        }
        preset_card.append(&preset_btns);
        content.append(&preset_card);

        let features_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(14)
            .build();
        content.append(&features_box);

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
