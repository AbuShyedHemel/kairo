// SPDX-License-Identifier: GPL-3.0-or-later

use crate::dbus_client::KairoClient;
use crate::views::system_tab::clear_box;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Entry, Label, Orientation, ScrolledWindow, SearchEntry, TextView,
};
use kairo_core::metrics::format_bytes;
use kairo_core::scratchpad::{ScratchpadNote, text_stats};
use kairo_core::snippets::Snippet;
use libadwaita as adw;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
pub struct ToolsTab {
    pub root: ScrolledWindow,
    client: KairoClient,
    toast: adw::ToastOverlay,
    color_label: Label,
    snippets_list: GtkBox,
    snippet_search: SearchEntry,
    pad_tabs: GtkBox,
    pad_title: Entry,
    pad_view: TextView,
    pad_stats: Label,
    active_note: Rc<RefCell<Option<ScratchpadNote>>>,
    cleaner_box: GtkBox,
}

impl ToolsTab {
    pub fn new(client: KairoClient, toast: adw::ToastOverlay) -> Self {
        let content = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(14)
            .margin_top(12)
            .margin_bottom(16)
            .margin_start(14)
            .margin_end(14)
            .build();

        // Capture & Color Picker Card
        let cap_card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(8)
            .css_classes(["kairo-card"])
            .build();
        cap_card.append(
            &Label::builder()
                .label("Screen Color Picker & Capture")
                .halign(Align::Start)
                .css_classes(["heading"])
                .build(),
        );
        let cap_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .build();
        let pick_btn = Button::with_label("Pick Color (Copies HEX)");
        pick_btn.add_css_class("suggested-action");
        let shot_btn = Button::with_label("Take Screenshot");
        let color_label = Label::builder()
            .label("No color picked yet")
            .hexpand(true)
            .halign(Align::Start)
            .selectable(true)
            .css_classes(["kairo-mono"])
            .build();
        cap_row.append(&pick_btn);
        cap_row.append(&shot_btn);
        cap_row.append(&color_label);
        cap_card.append(&cap_row);
        content.append(&cap_card);

        // Text Snippets Card
        let snip_card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(8)
            .css_classes(["kairo-card"])
            .build();
        snip_card.append(
            &Label::builder()
                .label("Text Snippets ({{date}}, {{time}}, {{clipboard}}, {{uuid}})")
                .halign(Align::Start)
                .css_classes(["heading"])
                .build(),
        );
        let snippet_search = SearchEntry::builder()
            .placeholder_text("Filter snippets by trigger or title...")
            .build();
        snip_card.append(&snippet_search);

        let add_row = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(6)
            .build();
        let new_trig = Entry::builder()
            .placeholder_text(";sig")
            .width_chars(8)
            .build();
        let new_title = Entry::builder()
            .placeholder_text("Title")
            .width_chars(14)
            .build();
        let new_body = Entry::builder()
            .placeholder_text("Snippet body (e.g. Best regards, {{date}})")
            .hexpand(true)
            .build();
        let add_snip_btn = Button::with_label("Add");
        add_row.append(&new_trig);
        add_row.append(&new_title);
        add_row.append(&new_body);
        add_row.append(&add_snip_btn);
        snip_card.append(&add_row);

        let snippets_list = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(6)
            .build();
        snip_card.append(&snippets_list);
        content.append(&snip_card);

        // Scratchpad Card
        let pad_card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(8)
            .css_classes(["kairo-card"])
            .build();
        let pad_hdr = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .build();
        pad_hdr.append(
            &Label::builder()
                .label("Scratchpad Notes")
                .hexpand(true)
                .halign(Align::Start)
                .css_classes(["heading"])
                .build(),
        );
        let new_tab_btn = Button::with_label("+ New Note");
        let save_tab_btn = Button::with_label("Save Note");
        save_tab_btn.add_css_class("suggested-action");
        let del_tab_btn = Button::with_label("Delete Note");
        del_tab_btn.add_css_class("flat");
        pad_hdr.append(&new_tab_btn);
        pad_hdr.append(&save_tab_btn);
        pad_hdr.append(&del_tab_btn);
        pad_card.append(&pad_hdr);

        let pad_tabs = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(6)
            .build();
        pad_card.append(&pad_tabs);

        let pad_title = Entry::builder().placeholder_text("Note title").build();
        pad_card.append(&pad_title);

        let pad_view = TextView::builder()
            .wrap_mode(gtk4::WrapMode::WordChar)
            .css_classes(["kairo-scratchpad"])
            .build();
        let pad_scroll = ScrolledWindow::builder()
            .min_content_height(150)
            .child(&pad_view)
            .build();
        pad_card.append(&pad_scroll);

        let pad_stats = Label::builder()
            .label("0 words · 0 chars")
            .halign(Align::Start)
            .css_classes(["caption", "dim-label"])
            .build();
        pad_card.append(&pad_stats);
        content.append(&pad_card);

        // System Cleaner Card
        let clean_card = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(8)
            .css_classes(["kairo-card"])
            .build();
        let clean_hdr = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(8)
            .build();
        clean_hdr.append(
            &Label::builder()
                .label("System Cache Cleaner (User-space Safe)")
                .hexpand(true)
                .halign(Align::Start)
                .css_classes(["heading"])
                .build(),
        );
        let scan_btn = Button::with_label("Scan Caches");
        clean_hdr.append(&scan_btn);
        clean_card.append(&clean_hdr);

        let cleaner_box = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(6)
            .build();
        clean_card.append(&cleaner_box);
        content.append(&clean_card);

        let root = ScrolledWindow::builder()
            .vexpand(true)
            .child(&content)
            .build();

        let this = Self {
            root,
            client,
            toast,
            color_label,
            snippets_list,
            snippet_search,
            pad_tabs,
            pad_title,
            pad_view,
            pad_stats,
            active_note: Rc::new(RefCell::new(None)),
            cleaner_box,
        };

        let w_pick = this.clone();
        pick_btn.connect_clicked(move |_| match w_pick.client.pick_color() {
            Ok(Some(c)) => {
                if let Some(disp) = gtk4::gdk::Display::default() {
                    disp.clipboard().set_text(&c.hex);
                }
                w_pick
                    .color_label
                    .set_text(&format!("{}  |  {}  |  {}", c.hex, c.rgb, c.hsl));
                w_pick
                    .toast
                    .add_toast(adw::Toast::new(&format!("Picked & copied {}", c.hex)));
            }
            _ => {
                w_pick
                    .toast
                    .add_toast(adw::Toast::new("Color picker canceled"));
            }
        });

        let w_shot = this.clone();
        shot_btn.connect_clicked(move |_| {
            let uri = w_shot.client.take_screenshot().unwrap_or_default();
            if uri.is_empty() {
                w_shot
                    .toast
                    .add_toast(adw::Toast::new("Screenshot canceled"));
            } else {
                w_shot
                    .toast
                    .add_toast(adw::Toast::new(&format!("Saved screenshot: {uri}")));
            }
        });

        let w_snip_q = this.clone();
        this.snippet_search
            .connect_search_changed(move |_| w_snip_q.reload_snippets());

        let w_add_snip = this.clone();
        add_snip_btn.connect_clicked(move |_| {
            let trig = new_trig.text().to_string();
            let title = new_title.text().to_string();
            let body = new_body.text().to_string();
            if title.trim().is_empty() || body.trim().is_empty() {
                return;
            }
            let snip = Snippet {
                id: format!(
                    "snip-{}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis()
                ),
                trigger: trig,
                title,
                body,
            };
            let _ = w_add_snip.client.upsert_snippet(&snip);
            new_trig.set_text("");
            new_title.set_text("");
            new_body.set_text("");
            w_add_snip.reload_snippets();
        });

        let w_pad_buf = this.clone();
        this.pad_view.buffer().connect_changed(move |buf| {
            let text = buf.text(&buf.start_iter(), &buf.end_iter(), false);
            let st = text_stats(&text);
            w_pad_buf.pad_stats.set_text(&format!(
                "{} words · {} chars · {} lines",
                st.words, st.chars, st.lines
            ));
        });

        let w_new_note = this.clone();
        new_tab_btn.connect_clicked(move |_| {
            let id = format!(
                "note-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs()
            );
            let note = ScratchpadNote {
                id,
                title: "New Note".to_string(),
                content: String::new(),
                updated_at: 0,
            };
            let _ = w_new_note.client.save_scratchpad(&note);
            w_new_note.load_note(note);
            w_new_note.reload_scratchpad();
        });

        let w_save_note = this.clone();
        save_tab_btn.connect_clicked(move |_| {
            w_save_note.save_current_note();
        });

        let w_del_note = this.clone();
        del_tab_btn.connect_clicked(move |_| {
            w_del_note.delete_current_note();
        });

        let w_scan = this.clone();
        scan_btn.connect_clicked(move |_| w_scan.reload_cleaner());

        this.reload_snippets();
        this.reload_scratchpad();
        this.reload_cleaner();
        this
    }

    pub fn reload_snippets(&self) {
        clear_box(&self.snippets_list);
        let q = self.snippet_search.text().to_string();
        let list = self.client.snippets(&q).unwrap_or_default();
        for s in list {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(8)
                .build();
            let lbl = Label::builder()
                .label(format!("[{}] {} — {}", s.trigger, s.title, s.body))
                .hexpand(true)
                .halign(Align::Start)
                .ellipsize(gtk4::pango::EllipsizeMode::End)
                .build();
            let copy_btn = Button::with_label("Copy Expanded");
            let del_btn = Button::with_label("✕");
            del_btn.add_css_class("flat");

            let c1 = self.client.clone();
            let t1 = self.toast.clone();
            let sid = s.id.clone();
            copy_btn.connect_clicked(move |_| {
                if let Ok(expanded) = c1.copy_snippet(&sid) {
                    if let Some(disp) = gtk4::gdk::Display::default() {
                        disp.clipboard().set_text(&expanded);
                    }
                    t1.add_toast(adw::Toast::new(&format!("Copied: {expanded}")));
                }
            });

            let w = self.clone();
            let sid2 = s.id.clone();
            del_btn.connect_clicked(move |_| {
                let _ = w.client.delete_snippet(&sid2);
                w.reload_snippets();
            });

            row.append(&lbl);
            row.append(&copy_btn);
            row.append(&del_btn);
            self.snippets_list.append(&row);
        }
    }

    fn load_note(&self, note: ScratchpadNote) {
        self.pad_title.set_text(&note.title);
        self.pad_view.buffer().set_text(&note.content);
        *self.active_note.borrow_mut() = Some(note);
    }

    fn save_current_note(&self) {
        let mut guard = self.active_note.borrow_mut();
        if let Some(ref mut note) = *guard {
            let buf = self.pad_view.buffer();
            note.title = self.pad_title.text().to_string();
            note.content = buf
                .text(&buf.start_iter(), &buf.end_iter(), false)
                .to_string();
            note.updated_at = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as i64;
            if self.client.save_scratchpad(note).unwrap_or(false) {
                self.toast
                    .add_toast(adw::Toast::new("Scratchpad note saved"));
            }
        }
        drop(guard);
        self.reload_scratchpad();
    }

    fn delete_current_note(&self) {
        let id_opt = self.active_note.borrow().as_ref().map(|n| n.id.clone());
        if let Some(id) = id_opt
            && self.client.delete_scratchpad(&id).unwrap_or(false)
        {
            *self.active_note.borrow_mut() = None;
            self.pad_title.set_text("");
            self.pad_view.buffer().set_text("");
            self.toast
                .add_toast(adw::Toast::new("Deleted scratchpad note"));
            self.reload_scratchpad();
        }
    }

    pub fn reload_scratchpad(&self) {
        clear_box(&self.pad_tabs);
        let notes = self.client.scratchpad_notes().unwrap_or_default();
        if self.active_note.borrow().is_none()
            && let Some(first) = notes.first().cloned()
        {
            self.load_note(first);
        }
        for note in notes {
            let btn = Button::with_label(&note.title);
            let w = self.clone();
            let n = note.clone();
            btn.connect_clicked(move |_| w.load_note(n.clone()));
            self.pad_tabs.append(&btn);
        }
    }

    pub fn reload_cleaner(&self) {
        clear_box(&self.cleaner_box);
        let targets = self.client.scan_cleaner().unwrap_or_default();
        for tgt in targets {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(8)
                .build();
            let lbl = Label::builder()
                .label(format!(
                    "{} — {} ({} files)",
                    tgt.title,
                    format_bytes(tgt.bytes),
                    tgt.item_count
                ))
                .hexpand(true)
                .halign(Align::Start)
                .build();
            let clean_btn = Button::with_label("Clean");
            if tgt.bytes == 0 {
                clean_btn.set_sensitive(false);
            } else {
                clean_btn.add_css_class("destructive-action");
            }
            let w = self.clone();
            let tid = tgt.id.clone();
            clean_btn.connect_clicked(move |_| {
                let freed = w.client.clean_target(&tid).unwrap_or(0);
                w.toast
                    .add_toast(adw::Toast::new(&format!("Freed {}", format_bytes(freed))));
                w.reload_cleaner();
            });
            row.append(&lbl);
            row.append(&clean_btn);
            self.cleaner_box.append(&row);
        }
    }
}
