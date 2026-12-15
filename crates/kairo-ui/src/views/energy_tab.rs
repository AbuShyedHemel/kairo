// SPDX-License-Identifier: GPL-3.0-or-later

use crate::dbus_client::KairoClient;
use crate::views::system_tab::clear_box;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Label, Orientation, Scale, ScrolledWindow};
use kairo_core::metrics::KeepAwakeStatus;
use libadwaita as adw;

#[derive(Clone)]
pub struct EnergyTab {
    pub root: ScrolledWindow,
    client: KairoClient,
    ka_status_lbl: Label,
    displays_box: GtkBox,
    toggles_box: GtkBox,
    toast: adw::ToastOverlay,
}

impl EnergyTab {
    pub fn new(client: KairoClient, toast: adw::ToastOverlay) -> Self {
        let content = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(14)
            .margin_top(12)
            .margin_bottom(16)
            .margin_start(14)
            .margin_end(14)
            .build();

        // Keep Awake (Caffeine)
        let ka_card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(10)
            .css_classes(["kairo-card"])
            .build();
        ka_card.append(
            &Label::builder()
                .label("Keep Awake (Caffeine)")
                .halign(Align::Start)
                .css_classes(["heading"])
                .build(),
        );
        let ka_status_lbl = Label::builder()
            .label("Status: Inactive (system sleeps normally)")
            .halign(Align::Start)
            .css_classes(["dim-label"])
            .build();
        ka_card.append(&ka_status_lbl);

        let ka_btns = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .build();
        for (label, mins) in [
            ("15 min", 15u32),
            ("30 min", 30),
            ("1 hour", 60),
            ("2 hours", 120),
            ("Indefinite (∞)", 0),
        ] {
            let b = Button::with_label(label);
            let c = client.clone();
            let lbl = ka_status_lbl.clone();
            let t = toast.clone();
            b.connect_clicked(move |_| {
                if let Ok(st) = c.toggle_keep_awake(mins) {
                    update_ka_label(&lbl, &st);
                    t.add_toast(adw::Toast::new(if st.active {
                        "Keep Awake enabled"
                    } else {
                        "Keep Awake disabled"
                    }));
                }
            });
            ka_btns.append(&b);
        }
        ka_card.append(&ka_btns);
        content.append(&ka_card);

        // Display Brightness
        let disp_card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(10)
            .css_classes(["kairo-card"])
            .build();
        let disp_hdr = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .build();
        disp_hdr.append(
            &Label::builder()
                .label("Display Brightness")
                .hexpand(true)
                .halign(Align::Start)
                .css_classes(["heading"])
                .build(),
        );
        let ddc_btn = Button::with_label("Scan External DDC/CI Monitors");
        disp_hdr.append(&ddc_btn);
        disp_card.append(&disp_hdr);

        let displays_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(8)
            .build();
        disp_card.append(&displays_box);
        content.append(&disp_card);

        // Quick Toggles
        let toggles_card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(10)
            .css_classes(["kairo-card"])
            .build();
        toggles_card.append(
            &Label::builder()
                .label("Quick System Toggles")
                .halign(Align::Start)
                .css_classes(["heading"])
                .build(),
        );
        let toggles_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(8)
            .build();
        toggles_card.append(&toggles_box);
        content.append(&toggles_card);

        let root = ScrolledWindow::builder()
            .vexpand(true)
            .child(&content)
            .build();

        let this = Self {
            root,
            client,
            ka_status_lbl,
            displays_box,
            toggles_box,
            toast,
        };

        let w = this.clone();
        ddc_btn.connect_clicked(move |_| w.reload_displays(true));

        this.reload_displays(false);
        this.reload_toggles();
        this
    }

    pub fn update_keep_awake(&self, st: &KeepAwakeStatus) {
        update_ka_label(&self.ka_status_lbl, st);
    }

    pub fn reload_displays(&self, include_ddc: bool) {
        clear_box(&self.displays_box);
        let mons = self.client.displays(include_ddc).unwrap_or_default();
        if mons.is_empty() {
            self.displays_box.append(
                &Label::builder()
                    .label("No controllable backlight found. Click Scan External DDC/CI if using external displays.")
                    .halign(Align::Start)
                    .wrap(true)
                    .css_classes(["dim-label"])
                    .build(),
            );
            return;
        }

        for m in mons {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(10)
                .build();
            let name = Label::builder()
                .label(&m.name)
                .hexpand(true)
                .halign(Align::Start)
                .build();
            let pct_lbl = Label::builder()
                .label(format!("{}%", m.brightness_pct))
                .width_chars(5)
                .css_classes(["kairo-mono"])
                .build();
            let scale = Scale::with_range(Orientation::Horizontal, 5.0, 100.0, 1.0);
            scale.set_hexpand(true);
            scale.set_value(m.brightness_pct as f64);

            let c = self.client.clone();
            let mid = m.id.clone();
            let pl = pct_lbl.clone();
            scale.connect_value_changed(move |s| {
                let v = s.value().round() as u32;
                pl.set_text(&format!("{v}%"));
                let _ = c.set_brightness(&mid, v);
            });

            row.append(&name);
            row.append(&scale);
            row.append(&pct_lbl);
            self.displays_box.append(&row);
        }
    }

    pub fn reload_toggles(&self) {
        clear_box(&self.toggles_box);
        let st = self.client.quick_toggle_state().unwrap_or_default();

        let grid1 = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .homogeneous(true)
            .build();
        let grid2 = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .homogeneous(true)
            .build();

        let items = [
            (
                if st.dark_mode {
                    "Theme: Dark"
                } else {
                    "Theme: Light"
                },
                "toggle-dark-mode",
                &grid1,
            ),
            (
                if st.dnd_enabled {
                    "DND: On"
                } else {
                    "DND: Off"
                },
                "toggle-dnd",
                &grid1,
            ),
            (
                &format!(
                    "Power: {}",
                    st.power_profile.as_deref().unwrap_or("default")
                ),
                "cycle-power-profile",
                &grid1,
            ),
            (
                match st.bluetooth_powered {
                    Some(true) => "Bluetooth: On",
                    Some(false) => "Bluetooth: Off",
                    None => "Bluetooth",
                },
                "toggle-bluetooth",
                &grid2,
            ),
            ("Lock Screen", "lock-screen", &grid2),
            ("Empty Trash", "empty-trash", &grid2),
        ];

        for (label, action, row_box) in items {
            let btn = Button::with_label(label);
            let c = self.client.clone();
            let w = self.clone();
            let act = action.to_string();
            let t = self.toast.clone();
            btn.connect_clicked(move |_| {
                if c.run_quick_toggle(&act).unwrap_or(false) {
                    t.add_toast(adw::Toast::new(&format!("Executed {act}")));
                    w.reload_toggles();
                }
            });
            row_box.append(&btn);
        }

        self.toggles_box.append(&grid1);
        self.toggles_box.append(&grid2);
    }
}

fn update_ka_label(lbl: &Label, st: &KeepAwakeStatus) {
    if st.active {
        lbl.set_text(&format!("Status: Active ({})", st.mode_label));
    } else {
        lbl.set_text("Status: Inactive (system sleeps normally)");
    }
}
