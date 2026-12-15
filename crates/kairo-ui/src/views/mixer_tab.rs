// SPDX-License-Identifier: GPL-3.0-or-later

use crate::dbus_client::KairoClient;
use crate::views::system_tab::clear_box;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Label, Orientation, Scale, ScrolledWindow};
use libadwaita as adw;

#[derive(Clone)]
pub struct MixerTab {
    pub root: GtkBox,
    client: KairoClient,
    body: GtkBox,
    mic_btn: Button,
    toast: adw::ToastOverlay,
}

impl MixerTab {
    pub fn new(client: KairoClient, toast: adw::ToastOverlay) -> Self {
        let root = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(12)
            .margin_top(12)
            .margin_bottom(14)
            .margin_start(14)
            .margin_end(14)
            .build();

        let top_bar = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .build();
        let hdr = Label::builder()
            .label("PipeWire Audio Mixer & Devices")
            .hexpand(true)
            .halign(Align::Start)
            .css_classes(["heading"])
            .build();
        let mic_btn = Button::with_label("Toggle Mic Mute");
        let refresh_btn = Button::with_label("Refresh");
        top_bar.append(&hdr);
        top_bar.append(&mic_btn);
        top_bar.append(&refresh_btn);
        root.append(&top_bar);

        let body = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(12)
            .build();
        let scroll = ScrolledWindow::builder().vexpand(true).child(&body).build();
        root.append(&scroll);

        let this = Self {
            root,
            client,
            body,
            mic_btn: mic_btn.clone(),
            toast,
        };

        let w1 = this.clone();
        mic_btn.connect_clicked(move |_| {
            let muted = w1.client.toggle_mic_mute().unwrap_or(false);
            w1.toast.add_toast(adw::Toast::new(if muted {
                "All microphones muted"
            } else {
                "Microphones unmuted"
            }));
            w1.reload();
        });

        let w2 = this.clone();
        refresh_btn.connect_clicked(move |_| w2.reload());

        this.reload();
        this
    }

    pub fn reload(&self) {
        clear_box(&self.body);
        let state = self.client.audio_state().unwrap_or_default();

        if state.mic_muted {
            self.mic_btn.set_label("Mic: MUTED");
            self.mic_btn.add_css_class("destructive-action");
        } else {
            self.mic_btn.set_label("Mic: Active (Mute)");
            self.mic_btn.remove_css_class("destructive-action");
        }

        // Per-App Streams (with >100% boost!)
        let app_card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(10)
            .css_classes(["kairo-card"])
            .build();
        app_card.append(
            &Label::builder()
                .label("Per-App Volume (supports up to 150% boost)")
                .halign(Align::Start)
                .css_classes(["heading"])
                .build(),
        );

        if state.streams.is_empty() {
            app_card.append(
                &Label::builder()
                    .label("No active audio streams playing right now.")
                    .halign(Align::Start)
                    .css_classes(["dim-label"])
                    .build(),
            );
        } else {
            for stream in &state.streams {
                let title = if let Some(ref media) = stream.media_name {
                    format!("{} — {}", stream.app_name, media)
                } else {
                    stream.app_name.clone()
                };
                self.add_volume_row(
                    &app_card,
                    stream.id,
                    &title,
                    stream.volume as f64,
                    stream.muted,
                    1.5,
                );
            }
        }
        self.body.append(&app_card);

        // Output Devices
        let sink_card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(10)
            .css_classes(["kairo-card"])
            .build();
        sink_card.append(
            &Label::builder()
                .label("Output Devices")
                .halign(Align::Start)
                .css_classes(["heading"])
                .build(),
        );
        for sink in &state.sinks {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(8)
                .build();
            let def_btn = Button::with_label(if sink.is_default {
                "★ Default"
            } else {
                "Use"
            });
            if sink.is_default {
                def_btn.add_css_class("suggested-action");
            }
            let c = self.client.clone();
            let w = self.clone();
            let id = sink.id;
            def_btn.connect_clicked(move |_| {
                let _ = c.set_default_sink(id);
                w.reload();
            });
            row.append(&def_btn);
            let inner = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .hexpand(true)
                .build();
            self.add_volume_row(
                &inner,
                sink.id,
                &sink.description,
                sink.volume as f64,
                sink.muted,
                1.5,
            );
            row.append(&inner);
            sink_card.append(&row);
        }
        self.body.append(&sink_card);

        // Input Devices
        let src_card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(10)
            .css_classes(["kairo-card"])
            .build();
        src_card.append(
            &Label::builder()
                .label("Input Microphones")
                .halign(Align::Start)
                .css_classes(["heading"])
                .build(),
        );
        for src in &state.sources {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(8)
                .build();
            let def_btn = Button::with_label(if src.is_default { "★ Default" } else { "Use" });
            if src.is_default {
                def_btn.add_css_class("suggested-action");
            }
            let c = self.client.clone();
            let w = self.clone();
            let id = src.id;
            def_btn.connect_clicked(move |_| {
                let _ = c.set_default_source(id);
                w.reload();
            });
            row.append(&def_btn);
            let inner = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .hexpand(true)
                .build();
            self.add_volume_row(
                &inner,
                src.id,
                &src.description,
                src.volume as f64,
                src.muted,
                1.0,
            );
            row.append(&inner);
            src_card.append(&row);
        }
        self.body.append(&src_card);
    }

    fn add_volume_row(
        &self,
        parent: &GtkBox,
        node_id: u32,
        title: &str,
        volume: f64,
        muted: bool,
        max_vol: f64,
    ) {
        let row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .build();
        let lbl = Label::builder()
            .label(title)
            .hexpand(true)
            .halign(Align::Start)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        let pct_lbl = Label::builder()
            .label(format!("{:.0}%", volume * 100.0))
            .width_chars(5)
            .css_classes(["kairo-mono"])
            .build();
        let scale = Scale::with_range(Orientation::Horizontal, 0.0, max_vol, 0.05);
        scale.set_hexpand(true);
        scale.set_value(volume.clamp(0.0, max_vol));

        let mute_btn = Button::with_label(if muted { "Muted" } else { "Mute" });
        if muted {
            mute_btn.add_css_class("destructive-action");
        }

        let c_vol = self.client.clone();
        let pct_lbl_c = pct_lbl.clone();
        scale.connect_value_changed(move |s| {
            let v = s.value();
            pct_lbl_c.set_text(&format!("{:.0}%", v * 100.0));
            let _ = c_vol.set_audio_volume(node_id, v);
        });

        let c_mute = self.client.clone();
        let w = self.clone();
        mute_btn.connect_clicked(move |_| {
            let _ = c_mute.set_audio_mute(node_id, !muted);
            w.reload();
        });

        row.append(&lbl);
        row.append(&scale);
        row.append(&pct_lbl);
        row.append(&mute_btn);
        parent.append(&row);
    }
}
