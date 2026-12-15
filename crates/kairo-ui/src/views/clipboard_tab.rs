// SPDX-License-Identifier: GPL-3.0-or-later

use crate::dbus_client::KairoClient;
use crate::views::system_tab::clear_box;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, CheckButton, Entry, Label, Orientation, ScrolledWindow,
    SearchEntry,
};
use kairo_core::clipboard::ClipboardItemKind;
use kairo_core::url_cleaner::clean_url;
use libadwaita as adw;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone)]
pub struct ClipboardTab {
    pub root: GtkBox,
    client: KairoClient,
    search: SearchEntry,
    regex_check: CheckButton,
    private_btn: Button,
    list_box: GtkBox,
    toast: adw::ToastOverlay,
    private_state: Rc<Cell<bool>>,
}

impl ClipboardTab {
    pub fn new(client: KairoClient, toast: adw::ToastOverlay) -> Self {
        let root = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(10)
            .margin_top(12)
            .margin_bottom(14)
            .margin_start(14)
            .margin_end(14)
            .build();

        let toolbar = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .build();
        let search = SearchEntry::builder()
            .placeholder_text("Search clipboard history...")
            .hexpand(true)
            .build();
        let regex_check = CheckButton::with_label("Regex");
        let private_btn = Button::with_label("Private: Off");
        let clear_btn = Button::with_label("Clear Unpinned");
        clear_btn.add_css_class("destructive-action");

        toolbar.append(&search);
        toolbar.append(&regex_check);
        toolbar.append(&private_btn);
        toolbar.append(&clear_btn);
        root.append(&toolbar);

        // Quick URL Cleaner bar
        let url_bar = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .css_classes(["kairo-card"])
            .build();
        let url_entry = Entry::builder()
            .placeholder_text("Paste any tracking URL here to clean & copy (utm_*, fbclid, si...)")
            .hexpand(true)
            .build();
        let clean_btn = Button::with_label("Clean & Copy");
        clean_btn.add_css_class("suggested-action");
        url_bar.append(&url_entry);
        url_bar.append(&clean_btn);
        root.append(&url_bar);

        let list_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(8)
            .build();
        let scroll = ScrolledWindow::builder()
            .vexpand(true)
            .child(&list_box)
            .build();
        root.append(&scroll);

        let this = Self {
            root,
            client,
            search,
            regex_check,
            private_btn,
            list_box,
            toast,
            private_state: Rc::new(Cell::new(false)),
        };

        let w1 = this.clone();
        this.search.connect_search_changed(move |_| w1.reload());

        let w2 = this.clone();
        this.regex_check.connect_toggled(move |_| w2.reload());

        let w3 = this.clone();
        this.private_btn.connect_clicked(move |_| {
            let next = !w3.private_state.get();
            if w3.client.set_clipboard_private(next).unwrap_or(false) {
                w3.set_private_ui(next);
                w3.toast.add_toast(adw::Toast::new(if next {
                    "Private Clipboard enabled (capture paused)"
                } else {
                    "Clipboard capture resumed"
                }));
            }
        });

        let w4 = this.clone();
        clear_btn.connect_clicked(move |_| {
            let removed = w4.client.clear_clipboard(true).unwrap_or(0);
            w4.toast.add_toast(adw::Toast::new(&format!(
                "Cleared {removed} unpinned items"
            )));
            w4.reload();
        });

        let w5 = this.clone();
        clean_btn.connect_clicked(move |_| {
            let input = url_entry.text().to_string();
            if let Some(res) = clean_url(&input) {
                let _ = w5.client.push_clipboard_text(&res.cleaned);
                if let Some(disp) = gtk4::gdk::Display::default() {
                    disp.clipboard().set_text(&res.cleaned);
                }
                url_entry.set_text(&res.cleaned);
                w5.toast.add_toast(adw::Toast::new(&format!(
                    "Cleaned {} tracker(s) & copied!",
                    res.removed_params.len()
                )));
                w5.reload();
            } else {
                w5.toast
                    .add_toast(adw::Toast::new("No tracking parameters found in URL"));
            }
        });

        this.reload();
        this
    }

    pub fn set_private_ui(&self, is_private: bool) {
        self.private_state.set(is_private);
        if is_private {
            self.private_btn.set_label("Private: ON");
            self.private_btn.add_css_class("suggested-action");
        } else {
            self.private_btn.set_label("Private: Off");
            self.private_btn.remove_css_class("suggested-action");
        }
    }

    pub fn reload(&self) {
        clear_box(&self.list_box);
        let q = self.search.text().to_string();
        let regex = self.regex_check.is_active();
        let items = self
            .client
            .clipboard_history(&q, regex, 80)
            .unwrap_or_default();

        if items.is_empty() {
            let empty = Label::builder()
                .label("No clipboard entries yet. Copy text, links, or images anywhere.")
                .margin_top(24)
                .css_classes(["dim-label"])
                .build();
            self.list_box.append(&empty);
            return;
        }

        for entry in items {
            let card = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(10)
                .css_classes(["kairo-card"])
                .build();

            let left = GtkBox::builder()
                .orientation(Orientation::Vertical)
                .spacing(4)
                .hexpand(true)
                .build();

            let badge_txt = match entry.kind {
                ClipboardItemKind::Url => "URL",
                ClipboardItemKind::Image => "IMAGE",
                ClipboardItemKind::Files => "FILES",
                ClipboardItemKind::Text => "TEXT",
            };
            let pin_tag = if entry.pinned { "★ PINNED · " } else { "" };
            let meta = Label::builder()
                .label(format!("{pin_tag}{badge_txt} · {} bytes", entry.byte_size))
                .halign(Align::Start)
                .css_classes(["caption", "dim-label"])
                .build();
            let preview = Label::builder()
                .label(&entry.preview)
                .halign(Align::Start)
                .wrap(true)
                .selectable(true)
                .build();
            left.append(&meta);
            left.append(&preview);
            card.append(&left);

            let actions = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(4)
                .valign(Align::Center)
                .build();

            let copy_btn = Button::with_label("Copy");
            let plain_btn = Button::with_label("Plain");
            let pin_btn = Button::with_label(if entry.pinned { "Unpin" } else { "Pin" });
            let del_btn = Button::with_label("✕");
            del_btn.add_css_class("flat");

            let c1 = self.client.clone();
            let t1 = self.toast.clone();
            let id = entry.id;
            let txt_opt = entry.text_content.clone();
            copy_btn.connect_clicked(move |_| {
                if let Some(ref t) = txt_opt
                    && let Some(disp) = gtk4::gdk::Display::default()
                {
                    disp.clipboard().set_text(t);
                }
                let _ = c1.select_clipboard(id, false);
                t1.add_toast(adw::Toast::new("Copied to clipboard"));
            });

            let c2 = self.client.clone();
            let t2 = self.toast.clone();
            let txt_opt2 = entry.text_content.clone();
            plain_btn.connect_clicked(move |_| {
                if let Some(ref t) = txt_opt2 {
                    let clean: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
                    if let Some(disp) = gtk4::gdk::Display::default() {
                        disp.clipboard().set_text(&clean);
                    }
                }
                let _ = c2.select_clipboard(id, true);
                t2.add_toast(adw::Toast::new("Copied as plain text"));
            });

            let w_pin = self.clone();
            pin_btn.connect_clicked(move |_| {
                let _ = w_pin.client.toggle_pin_clipboard(id);
                w_pin.reload();
            });

            let w_del = self.clone();
            del_btn.connect_clicked(move |_| {
                let _ = w_del.client.delete_clipboard(id);
                w_del.reload();
            });

            actions.append(&copy_btn);
            if entry.text_content.is_some() {
                actions.append(&plain_btn);
            }
            actions.append(&pin_btn);
            actions.append(&del_btn);
            card.append(&actions);
            self.list_box.append(&card);
        }
    }
}
