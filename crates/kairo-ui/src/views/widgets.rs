// SPDX-License-Identifier: GPL-3.0-or-later

//! Small, reusable building blocks shared by the Kairo panels so every tab uses the
//! same card, value and meter styling.

use gtk4::pango::EllipsizeMode;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Image, Label, LevelBar, Orientation};

pub fn clear_box(bx: &GtkBox) {
    while let Some(child) = bx.first_child() {
        bx.remove(&child);
    }
}

/// Picks the first icon name the current theme can render (Kairo's bundled symbolic
/// icons first, then a stock Adwaita fallback).
pub fn themed_icon(candidates: &[&'static str]) -> &'static str {
    let Some(display) = gtk4::gdk::Display::default() else {
        return candidates.last().copied().unwrap_or("image-missing");
    };
    let theme = gtk4::IconTheme::for_display(&display);
    candidates
        .iter()
        .copied()
        .find(|n| theme.has_icon(n))
        .unwrap_or_else(|| candidates.last().copied().unwrap_or("image-missing"))
}

/// Severity used to tint meters, badges and values.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Ok,
    Warn,
    Crit,
    Neutral,
}

impl Level {
    pub fn from_thresholds(value: f32, warn: f32, crit: f32) -> Self {
        if value >= crit {
            Level::Crit
        } else if value >= warn {
            Level::Warn
        } else {
            Level::Ok
        }
    }

    fn class(self) -> &'static str {
        match self {
            Level::Ok => "ok",
            Level::Warn => "warn",
            Level::Crit => "crit",
            Level::Neutral => "neutral",
        }
    }
}

pub fn set_level_class(w: &impl IsA<gtk4::Widget>, level: Level) {
    for l in [Level::Ok, Level::Warn, Level::Crit, Level::Neutral] {
        w.remove_css_class(l.class());
    }
    w.add_css_class(level.class());
}

pub struct Card {
    pub root: GtkBox,
    pub badge: Label,
    /// Shown instead of the body when the module is disabled / unavailable.
    pub note: Label,
}

impl Card {
    pub fn set_badge(&self, text: &str, level: Level) {
        self.badge.set_visible(!text.is_empty());
        if self.badge.text() != text {
            self.badge.set_text(text);
        }
        set_level_class(&self.badge, level);
    }

    pub fn set_note(&self, text: Option<&str>) {
        match text {
            Some(t) => {
                self.note.set_text(t);
                self.note.set_visible(true);
            }
            None => self.note.set_visible(false),
        }
    }
}

/// A titled card with a tinted icon chip and an optional status pill on the right.
pub fn card(title: &str, icons: &[&'static str], accent: &str) -> Card {
    let root = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(10)
        .css_classes(["kairo-card"])
        .build();

    let header = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(10)
        .build();
    let icon = Image::from_icon_name(themed_icon(icons));
    icon.set_pixel_size(16);
    let chip = gtk4::CenterBox::builder()
        .css_classes(["kairo-chip", accent])
        .valign(Align::Center)
        .halign(Align::Start)
        .hexpand(false)
        .center_widget(&icon)
        .build();
    let title_lbl = Label::builder()
        .label(title)
        .halign(Align::Start)
        .hexpand(true)
        .css_classes(["kairo-card-title"])
        .build();
    let badge = Label::builder()
        .css_classes(["kairo-pill"])
        .valign(Align::Center)
        .visible(false)
        .build();
    header.append(&chip);
    header.append(&title_lbl);
    header.append(&badge);
    root.append(&header);

    let note = Label::builder()
        .halign(Align::Start)
        .wrap(true)
        .visible(false)
        .css_classes(["dim-label", "caption"])
        .build();
    root.append(&note);

    Card { root, badge, note }
}

/// Large figure with a smaller unit, baseline-aligned (e.g. `47` `°C`).
#[derive(Clone)]
pub struct BigValue {
    pub root: GtkBox,
    value: Label,
    unit: Label,
}

impl BigValue {
    pub fn new() -> Self {
        let root = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(3)
            .halign(Align::Start)
            .build();
        let value = Label::builder()
            .label("—")
            .valign(Align::BaselineFill)
            .css_classes(["kairo-value"])
            .build();
        let unit = Label::builder()
            .valign(Align::BaselineFill)
            .css_classes(["kairo-unit"])
            .build();
        root.append(&value);
        root.append(&unit);
        Self { root, value, unit }
    }

    pub fn set(&self, value: &str, unit: &str) {
        if self.value.text() != value {
            self.value.set_text(value);
        }
        if self.unit.text() != unit {
            self.unit.set_text(unit);
        }
    }

    pub fn set_level(&self, level: Level) {
        set_level_class(&self.value, level);
    }
}

/// Small "caption over value" statistic.
pub fn stat(key: &str) -> (GtkBox, Label) {
    let root = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(1)
        .hexpand(true)
        .build();
    let k = Label::builder()
        .label(key)
        .halign(Align::Start)
        .css_classes(["kairo-stat-key"])
        .build();
    let v = Label::builder()
        .label("—")
        .halign(Align::Start)
        .ellipsize(EllipsizeMode::End)
        .css_classes(["kairo-stat-value"])
        .build();
    root.append(&k);
    root.append(&v);
    (root, v)
}

/// Horizontal row of stats with equal widths.
pub fn stat_row(keys: &[&str]) -> (GtkBox, Vec<Label>) {
    let row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(12)
        .homogeneous(true)
        .build();
    let labels = keys
        .iter()
        .map(|k| {
            let (b, v) = stat(k);
            row.append(&b);
            v
        })
        .collect();
    (row, labels)
}

/// A continuous 0..1 meter with Kairo's own colouring (GTK's default low/high
/// offsets are removed so colour is driven purely by [`set_meter`]).
pub fn meter() -> LevelBar {
    let bar = LevelBar::builder()
        .min_value(0.0)
        .max_value(1.0)
        .mode(gtk4::LevelBarMode::Continuous)
        .hexpand(true)
        .valign(Align::Center)
        .css_classes(["kairo-meter"])
        .build();
    bar.remove_offset_value(Some(gtk4::LEVEL_BAR_OFFSET_LOW));
    bar.remove_offset_value(Some(gtk4::LEVEL_BAR_OFFSET_HIGH));
    bar.remove_offset_value(Some(gtk4::LEVEL_BAR_OFFSET_FULL));
    bar
}

pub fn set_meter(bar: &LevelBar, fraction: f64, level: Level) {
    let f = fraction.clamp(0.0, 1.0);
    if (bar.value() - f).abs() > 0.0005 {
        bar.set_value(f);
    }
    set_level_class(bar, level);
}

pub fn set_text_if_changed(label: &Label, text: &str) {
    if label.text() != text {
        label.set_text(text);
    }
}

/// Splits `"1.1 KB/s"` into `("1.1", "KB/s")` for [`BigValue`].
pub fn split_value_unit(s: &str) -> (String, String) {
    match s.rsplit_once(' ') {
        Some((v, u)) => (v.to_string(), u.to_string()),
        None => (s.to_string(), String::new()),
    }
}
