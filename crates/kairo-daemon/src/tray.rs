// SPDX-License-Identifier: GPL-3.0-or-later

use crate::dbus_api::spawn_ui_process;
use crate::state::DaemonState;
use kairo_core::config::TopBarMode;
use ksni::menu::{CheckmarkItem, MenuItem, StandardItem};
use ksni::{Icon, ToolTip, Tray};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct KairoTray {
    pub state: Arc<Mutex<DaemonState>>,
    pub summary_label: String,
    pub keep_awake_active: bool,
    pub mic_muted: bool,
    pub clipboard_private: bool,
    pub gnome_extension_active: bool,
    pub shutdown_tx: tokio::sync::watch::Sender<bool>,
}

impl KairoTray {
    pub fn new(
        state: Arc<Mutex<DaemonState>>,
        shutdown_tx: tokio::sync::watch::Sender<bool>,
        gnome_extension_active: bool,
    ) -> Self {
        Self {
            state,
            summary_label: "Kairo".to_string(),
            keep_awake_active: false,
            mic_muted: false,
            clipboard_private: false,
            gnome_extension_active,
            shutdown_tx,
        }
    }
}

impl Tray for KairoTray {
    fn id(&self) -> String {
        "io.github.abushyedhemel.Kairo".to_string()
    }

    fn title(&self) -> String {
        "Kairo".to_string()
    }

    fn icon_name(&self) -> String {
        "io.github.abushyedhemel.Kairo-symbolic".to_string()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![render_fallback_argb_icon()]
    }

    fn x_ayatana_label(&self) -> String {
        let mode = {
            let g = self.state.lock().unwrap();
            g.config.top_bar.mode
        };
        let hide_label = match mode {
            TopBarMode::GnomeExtension => true,
            TopBarMode::TrayOnly => false,
            TopBarMode::Auto => self.gnome_extension_active,
        };
        if hide_label {
            String::new()
        } else {
            self.summary_label.clone()
        }
    }

    fn x_ayatana_label_guide(&self) -> String {
        "CPU 100% · RAM 100% · 99°C · ↓999.9 MB/s · ↑999.9 MB/s · Disk 100%".to_string()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: "Kairo".to_string(),
            description: self.summary_label.clone(),
            icon_name: "io.github.abushyedhemel.Kairo".to_string(),
            icon_pixmap: Vec::new(),
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = spawn_ui_process("system");
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let state_ka = self.state.clone();
        let state_mic = self.state.clone();
        let state_priv = self.state.clone();
        let tx = self.shutdown_tx.clone();

        vec![
            MenuItem::Standard(StandardItem {
                label: self.summary_label.clone(),
                enabled: false,
                ..Default::default()
            }),
            MenuItem::Separator,
            MenuItem::Standard(StandardItem {
                label: "Open Control Panel".to_string(),
                activate: Box::new(|_| {
                    let _ = spawn_ui_process("system");
                }),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: "Clipboard History".to_string(),
                activate: Box::new(|_| {
                    let _ = spawn_ui_process("clipboard");
                }),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: "Audio Mixer".to_string(),
                activate: Box::new(|_| {
                    let _ = spawn_ui_process("mixer");
                }),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: "Energy, Brightness & Tools".to_string(),
                activate: Box::new(|_| {
                    let _ = spawn_ui_process("energy");
                }),
                ..Default::default()
            }),
            MenuItem::Separator,
            MenuItem::Checkmark(CheckmarkItem {
                label: "Keep Awake (30 min)".to_string(),
                checked: self.keep_awake_active,
                activate: Box::new(move |this: &mut Self| {
                    let mut g = state_ka.lock().unwrap();
                    let st = g.toggle_keep_awake(30);
                    this.keep_awake_active = st.active;
                }),
                ..Default::default()
            }),
            MenuItem::Checkmark(CheckmarkItem {
                label: "Mute Microphone".to_string(),
                checked: self.mic_muted,
                activate: Box::new(move |this: &mut Self| {
                    use kairo_platform::AudioBackend;
                    let mut g = state_mic.lock().unwrap();
                    if let Ok(m) = g.audio.toggle_mic_mute() {
                        g.cached_mic_muted = Some(m);
                        g.snapshot.mic_muted = Some(m);
                        this.mic_muted = m;
                    }
                }),
                ..Default::default()
            }),
            MenuItem::Checkmark(CheckmarkItem {
                label: "Private Clipboard Mode".to_string(),
                checked: self.clipboard_private,
                activate: Box::new(move |this: &mut Self| {
                    let mut g = state_priv.lock().unwrap();
                    let next = !g.config.clipboard.private_mode;
                    g.config.clipboard.private_mode = next;
                    g.snapshot.clipboard_private = next;
                    let _ = g.config.save_atomic(&g.config_path);
                    this.clipboard_private = next;
                }),
                ..Default::default()
            }),
            MenuItem::Separator,
            MenuItem::Standard(StandardItem {
                label: "Features Hub & Settings".to_string(),
                activate: Box::new(|_| {
                    let _ = spawn_ui_process("settings");
                }),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: "Quit Kairo Daemon".to_string(),
                activate: Box::new(move |_| {
                    let _ = tx.send(true);
                }),
                ..Default::default()
            }),
        ]
    }
}

/// Renders a crisp 22x22 ARGB32 fallback tray icon so the indicator displays cleanly
/// even when running directly from source without installed icon theme caches.
fn render_fallback_argb_icon() -> Icon {
    let w = 22usize;
    let h = 22usize;
    let mut data = vec![0u8; w * h * 4];
    let points: &[(usize, usize)] = &[
        (2, 11),
        (3, 11),
        (4, 11),
        (5, 11),
        (6, 11),
        (7, 8),
        (8, 5),
        (9, 8),
        (10, 12),
        (11, 16),
        (12, 13),
        (13, 9),
        (14, 7),
        (15, 11),
        (16, 11),
        (17, 11),
        (18, 11),
        (19, 11),
    ];

    for y in 0..h {
        for x in 0..w {
            let border = (x == 1 || x == w - 2) && (3..h - 3).contains(&y)
                || (y == 1 || y == h - 2) && (3..w - 3).contains(&x);
            if border {
                let idx = (y * w + x) * 4;
                data[idx] = 220;
                data[idx + 1] = 226;
                data[idx + 2] = 232;
                data[idx + 3] = 240;
            }
        }
    }

    for &(px, py) in points {
        for dy in 0..=1 {
            let yy = (py + dy).min(h - 1);
            let idx = (yy * w + px) * 4;
            data[idx] = 255;
            data[idx + 1] = 56;
            data[idx + 2] = 189;
            data[idx + 3] = 248;
        }
    }

    Icon {
        width: w as i32,
        height: h as i32,
        data,
    }
}
