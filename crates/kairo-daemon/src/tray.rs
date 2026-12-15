// SPDX-License-Identifier: GPL-3.0-or-later

use crate::dbus_api::spawn_ui_process;
use crate::state::DaemonState;
use kairo_core::clipboard::ClipboardEntry;
use kairo_core::config::{KairoConfig, TopBarMode, TopBarWidget};
use kairo_core::metrics::{TelemetrySnapshot, format_rate, format_temp};
use ksni::menu::{CheckmarkItem, MenuItem, StandardItem};
use ksni::{Handle, Icon, Status, ToolTip, Tray, TrayMethods};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

const ICON_INDEX_THEME: &str = include_str!("../../../assets/icons/status/index.theme");
const SVG_CPU: &str = include_str!("../../../assets/icons/status/kairo-cpu-symbolic.svg");
const SVG_RAM: &str = include_str!("../../../assets/icons/status/kairo-ram-symbolic.svg");
const SVG_TEMP: &str = include_str!("../../../assets/icons/status/kairo-temp-symbolic.svg");
const SVG_DOWN: &str = include_str!("../../../assets/icons/status/kairo-down-symbolic.svg");
const SVG_UP: &str = include_str!("../../../assets/icons/status/kairo-up-symbolic.svg");
const SVG_DISK: &str = include_str!("../../../assets/icons/status/kairo-disk-symbolic.svg");
const SVG_BAT: &str = include_str!("../../../assets/icons/status/kairo-battery-symbolic.svg");
const SVG_AWAKE: &str = include_str!("../../../assets/icons/status/kairo-awake-symbolic.svg");
const SVG_MIC: &str = include_str!("../../../assets/icons/status/kairo-mic-symbolic.svg");
const SVG_MIC_MUTED: &str =
    include_str!("../../../assets/icons/status/kairo-mic-muted-symbolic.svg");
const SVG_CLIP: &str = include_str!("../../../assets/icons/status/kairo-clipboard-symbolic.svg");
const SVG_HUB: &str =
    include_str!("../../../assets/icons/io.github.abushyedhemel.Kairo-symbolic.svg");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraySlot {
    Cpu,
    Memory,
    Temperature,
    NetworkDown,
    NetworkUp,
    Disk,
    Battery,
    KeepAwake,
    MicMute,
    Clipboard,
    HubFallback,
}

impl TraySlot {
    pub const fn from_widget(w: TopBarWidget) -> Self {
        match w {
            TopBarWidget::Cpu => TraySlot::Cpu,
            TopBarWidget::Memory => TraySlot::Memory,
            TopBarWidget::Temperature => TraySlot::Temperature,
            TopBarWidget::NetworkDown => TraySlot::NetworkDown,
            TopBarWidget::NetworkUp => TraySlot::NetworkUp,
            TopBarWidget::Disk => TraySlot::Disk,
            TopBarWidget::Battery => TraySlot::Battery,
            TopBarWidget::KeepAwake => TraySlot::KeepAwake,
            TopBarWidget::MicMute => TraySlot::MicMute,
            TopBarWidget::Clipboard => TraySlot::Clipboard,
        }
    }

    pub const fn to_widget(self) -> Option<TopBarWidget> {
        match self {
            TraySlot::Cpu => Some(TopBarWidget::Cpu),
            TraySlot::Memory => Some(TopBarWidget::Memory),
            TraySlot::Temperature => Some(TopBarWidget::Temperature),
            TraySlot::NetworkDown => Some(TopBarWidget::NetworkDown),
            TraySlot::NetworkUp => Some(TopBarWidget::NetworkUp),
            TraySlot::Disk => Some(TopBarWidget::Disk),
            TraySlot::Battery => Some(TopBarWidget::Battery),
            TraySlot::KeepAwake => Some(TopBarWidget::KeepAwake),
            TraySlot::MicMute => Some(TopBarWidget::MicMute),
            TraySlot::Clipboard => Some(TopBarWidget::Clipboard),
            TraySlot::HubFallback => None,
        }
    }

    pub const fn id_suffix(&self) -> &'static str {
        match self {
            TraySlot::Cpu => "cpu",
            TraySlot::Memory => "memory",
            TraySlot::Temperature => "temperature",
            TraySlot::NetworkDown => "net-down",
            TraySlot::NetworkUp => "net-up",
            TraySlot::Disk => "disk",
            TraySlot::Battery => "battery",
            TraySlot::KeepAwake => "keep-awake",
            TraySlot::MicMute => "mic-mute",
            TraySlot::Clipboard => "clipboard",
            TraySlot::HubFallback => "hub",
        }
    }

    pub const fn default_tab(&self) -> &'static str {
        match self {
            TraySlot::Cpu
            | TraySlot::Memory
            | TraySlot::Temperature
            | TraySlot::NetworkDown
            | TraySlot::NetworkUp
            | TraySlot::Disk => "system",
            TraySlot::Battery | TraySlot::KeepAwake => "energy",
            TraySlot::MicMute => "mixer",
            TraySlot::Clipboard => "clipboard",
            TraySlot::HubFallback => "topbar",
        }
    }

    pub const fn title(&self) -> &'static str {
        match self {
            TraySlot::Cpu => "Kairo CPU",
            TraySlot::Memory => "Kairo Memory",
            TraySlot::Temperature => "Kairo Temperature",
            TraySlot::NetworkDown => "Kairo Download",
            TraySlot::NetworkUp => "Kairo Upload",
            TraySlot::Disk => "Kairo Disk",
            TraySlot::Battery => "Kairo Battery",
            TraySlot::KeepAwake => "Kairo Keep Awake",
            TraySlot::MicMute => "Kairo Microphone",
            TraySlot::Clipboard => "Kairo Clipboard",
            TraySlot::HubFallback => "Kairo Control Center",
        }
    }
}

#[derive(Clone, Default)]
pub struct TrayRenderState {
    pub active: bool,
    pub order_idx: u32,
    pub label: String,
    pub guide: String,
    pub icon_name: String,
    pub tooltip: String,
    pub keep_awake_active: bool,
    pub mic_muted: bool,
    pub clipboard_private: bool,
    pub recent_clips: Vec<ClipboardEntry>,
}

#[derive(Clone)]
pub struct KairoItemTray {
    pub slot: TraySlot,
    pub state: Arc<Mutex<DaemonState>>,
    pub icon_theme_dir: String,
    pub render: TrayRenderState,
    pub shutdown_tx: tokio::sync::watch::Sender<bool>,
    pub tray_notify: Arc<Notify>,
}

impl Tray for KairoItemTray {
    fn id(&self) -> String {
        format!("io.github.abushyedhemel.Kairo.{}", self.slot.id_suffix())
    }

    fn title(&self) -> String {
        self.slot.title().to_string()
    }

    fn status(&self) -> Status {
        if self.render.active {
            Status::Active
        } else {
            Status::Passive
        }
    }

    fn icon_theme_path(&self) -> String {
        self.icon_theme_dir.clone()
    }

    fn icon_name(&self) -> String {
        self.render.icon_name.clone()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![render_fallback_argb_icon(self.slot)]
    }

    fn x_ayatana_label(&self) -> String {
        self.render.label.clone()
    }

    fn x_ayatana_label_guide(&self) -> String {
        self.render.guide.clone()
    }

    fn x_ayatana_ordering_index(&self) -> u32 {
        self.render.order_idx
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: self.slot.title().to_string(),
            description: self.render.tooltip.clone(),
            icon_name: self.render.icon_name.clone(),
            icon_pixmap: Vec::new(),
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        match self.slot {
            TraySlot::KeepAwake => {
                let mut g = self.state.lock().unwrap();
                let st = g.toggle_keep_awake(30);
                self.render.keep_awake_active = st.active;
                self.render.label = if st.active {
                    st.mode_label
                } else {
                    String::new()
                };
            }
            TraySlot::MicMute => {
                use kairo_platform::AudioBackend;
                let mut g = self.state.lock().unwrap();
                if let Ok(m) = g.audio.toggle_mic_mute() {
                    g.cached_mic_muted = Some(m);
                    g.snapshot.mic_muted = Some(m);
                    self.render.mic_muted = m;
                    self.render.label = if m {
                        "Muted".to_string()
                    } else {
                        String::new()
                    };
                }
            }
            _ => {
                let _ = spawn_ui_process(self.slot.default_tab());
            }
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items = Vec::new();
        items.push(MenuItem::Standard(StandardItem {
            label: self.render.tooltip.clone(),
            enabled: false,
            ..Default::default()
        }));
        items.push(MenuItem::Separator);

        if self.slot == TraySlot::Clipboard {
            if self.render.recent_clips.is_empty() {
                items.push(MenuItem::Standard(StandardItem {
                    label: "Clipboard history empty".to_string(),
                    enabled: false,
                    ..Default::default()
                }));
            } else {
                for clip in &self.render.recent_clips {
                    let prefix = if clip.pinned { "★ " } else { "" };
                    let short = truncate_chars(&clip.preview, 42);
                    let id = clip.id;
                    let st = self.state.clone();
                    items.push(MenuItem::Standard(StandardItem {
                        label: format!("{prefix}{short}"),
                        activate: Box::new(move |_| {
                            let mut g = st.lock().unwrap();
                            let _ = g.select_clipboard_item(id, false);
                        }),
                        ..Default::default()
                    }));
                }
            }
            items.push(MenuItem::Separator);
            let st_priv = self.state.clone();
            let notify_priv = self.tray_notify.clone();
            items.push(MenuItem::Checkmark(CheckmarkItem {
                label: "Private Clipboard Mode".to_string(),
                checked: self.render.clipboard_private,
                activate: Box::new(move |this: &mut Self| {
                    let mut g = st_priv.lock().unwrap();
                    let next = !g.config.clipboard.private_mode;
                    g.config.clipboard.private_mode = next;
                    g.snapshot.clipboard_private = next;
                    let _ = g.config.save_atomic(&g.config_path);
                    this.render.clipboard_private = next;
                    notify_priv.notify_one();
                }),
                ..Default::default()
            }));
            items.push(MenuItem::Standard(StandardItem {
                label: "Open Clipboard History".to_string(),
                activate: Box::new(|_| {
                    let _ = spawn_ui_process("clipboard");
                }),
                ..Default::default()
            }));
            items.push(MenuItem::Separator);
        } else {
            let tab = self.slot.default_tab();
            items.push(MenuItem::Standard(StandardItem {
                label: format!("Open {}", self.slot.title().trim_start_matches("Kairo ")),
                activate: Box::new(move |_| {
                    let _ = spawn_ui_process(tab);
                }),
                ..Default::default()
            }));
        }

        items.push(MenuItem::Standard(StandardItem {
            label: "System Monitor".to_string(),
            activate: Box::new(|_| {
                let _ = spawn_ui_process("system");
            }),
            ..Default::default()
        }));
        items.push(MenuItem::Standard(StandardItem {
            label: "Audio Mixer".to_string(),
            activate: Box::new(|_| {
                let _ = spawn_ui_process("mixer");
            }),
            ..Default::default()
        }));
        items.push(MenuItem::Standard(StandardItem {
            label: "Energy & Brightness".to_string(),
            activate: Box::new(|_| {
                let _ = spawn_ui_process("energy");
            }),
            ..Default::default()
        }));
        items.push(MenuItem::Standard(StandardItem {
            label: "Snippets, Scratchpad & Cleaner".to_string(),
            activate: Box::new(|_| {
                let _ = spawn_ui_process("tools");
            }),
            ..Default::default()
        }));
        items.push(MenuItem::Separator);

        let st_ka = self.state.clone();
        let notify_ka = self.tray_notify.clone();
        items.push(MenuItem::Checkmark(CheckmarkItem {
            label: "Keep Awake (30 min)".to_string(),
            checked: self.render.keep_awake_active,
            activate: Box::new(move |this: &mut Self| {
                let mut g = st_ka.lock().unwrap();
                let st = g.toggle_keep_awake(30);
                this.render.keep_awake_active = st.active;
                notify_ka.notify_one();
            }),
            ..Default::default()
        }));

        let st_mic = self.state.clone();
        let notify_mic = self.tray_notify.clone();
        items.push(MenuItem::Checkmark(CheckmarkItem {
            label: "Mute Microphone".to_string(),
            checked: self.render.mic_muted,
            activate: Box::new(move |this: &mut Self| {
                use kairo_platform::AudioBackend;
                let mut g = st_mic.lock().unwrap();
                if let Ok(m) = g.audio.toggle_mic_mute() {
                    g.cached_mic_muted = Some(m);
                    g.snapshot.mic_muted = Some(m);
                    this.render.mic_muted = m;
                    notify_mic.notify_one();
                }
            }),
            ..Default::default()
        }));

        items.push(MenuItem::Separator);

        if let Some(widget) = self.slot.to_widget() {
            let st_hide = self.state.clone();
            let notify_hide = self.tray_notify.clone();
            items.push(MenuItem::Standard(StandardItem {
                label: format!("Hide {} from Top Bar", widget.label()),
                activate: Box::new(move |this: &mut Self| {
                    let mut g = st_hide.lock().unwrap();
                    g.config.top_bar.widgets.retain(|w| *w != widget);
                    let _ = g.config.save_atomic(&g.config_path);
                    this.render.active = false;
                    notify_hide.notify_one();
                }),
                ..Default::default()
            }));
        }

        items.push(MenuItem::Standard(StandardItem {
            label: "Configure Top Bar Items…".to_string(),
            activate: Box::new(|_| {
                let _ = spawn_ui_process("topbar");
            }),
            ..Default::default()
        }));
        items.push(MenuItem::Standard(StandardItem {
            label: "Features Hub & Settings".to_string(),
            activate: Box::new(|_| {
                let _ = spawn_ui_process("settings");
            }),
            ..Default::default()
        }));

        let tx = self.shutdown_tx.clone();
        items.push(MenuItem::Standard(StandardItem {
            label: "Quit Kairo Daemon".to_string(),
            activate: Box::new(move |_| {
                let _ = tx.send(true);
            }),
            ..Default::default()
        }));

        items
    }
}

pub struct TrayCluster {
    handles: Vec<(TraySlot, Handle<KairoItemTray>)>,
    spawned_widgets: Vec<TopBarWidget>,
    gnome_extension_active: bool,
    icon_theme_dir: String,
    tray_notify: Arc<Notify>,
}

impl TrayCluster {
    pub async fn spawn_all(
        state: Arc<Mutex<DaemonState>>,
        shutdown_tx: tokio::sync::watch::Sender<bool>,
        tray_notify: Arc<Notify>,
        gnome_extension_active: bool,
    ) -> Self {
        let icon_theme_dir = ensure_bundled_icon_theme();
        let (cfg, snap, clips) = {
            let g = state.lock().unwrap();
            let clips = g.clipboard.query("", false, 6).unwrap_or_default();
            (g.config.clone(), g.snapshot.clone(), clips)
        };

        let mut cluster = Self {
            handles: Vec::new(),
            spawned_widgets: Vec::new(),
            gnome_extension_active,
            icon_theme_dir,
            tray_notify,
        };
        cluster
            .spawn_slots(state, shutdown_tx, &cfg, &snap, &clips)
            .await;
        cluster
    }

    async fn spawn_slots(
        &mut self,
        state: Arc<Mutex<DaemonState>>,
        shutdown_tx: tokio::sync::watch::Sender<bool>,
        cfg: &KairoConfig,
        snap: &TelemetrySnapshot,
        clips: &[ClipboardEntry],
    ) {
        let order = reversed_spawn_order(cfg);
        let any_active = compute_any_widget_active(cfg, snap, self.gnome_extension_active);
        self.spawned_widgets = cfg.top_bar.widgets.clone();

        for slot in order {
            let render = compute_slot_render(
                slot,
                cfg,
                snap,
                clips,
                self.gnome_extension_active,
                any_active,
            );
            let tray = KairoItemTray {
                slot,
                state: state.clone(),
                icon_theme_dir: self.icon_theme_dir.clone(),
                render,
                shutdown_tx: shutdown_tx.clone(),
                tray_notify: self.tray_notify.clone(),
            };
            if let Ok(handle) = tray.assume_sni_available(true).spawn().await {
                self.handles.push((slot, handle));
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    pub async fn sync(
        &mut self,
        state: Arc<Mutex<DaemonState>>,
        shutdown_tx: tokio::sync::watch::Sender<bool>,
        cfg: &KairoConfig,
        snap: &TelemetrySnapshot,
        clips: &[ClipboardEntry],
    ) {
        // If widget order changed, cleanly respawn in the new reversed order so
        // `ubuntu-appindicators` reflects the user's exact top-bar ordering.
        if order_changed(&self.spawned_widgets, &cfg.top_bar.widgets) {
            for (_, handle) in self.handles.drain(..) {
                handle.shutdown().await;
            }
            self.spawn_slots(state, shutdown_tx, cfg, snap, clips).await;
            return;
        }

        let any_active = compute_any_widget_active(cfg, snap, self.gnome_extension_active);
        for (slot, handle) in &self.handles {
            let next_render = compute_slot_render(
                *slot,
                cfg,
                snap,
                clips,
                self.gnome_extension_active,
                any_active,
            );
            let _ = handle
                .update(move |t| {
                    t.render = next_render;
                })
                .await;
        }
    }
}

fn order_changed(prev: &[TopBarWidget], next: &[TopBarWidget]) -> bool {
    // Only respawn when relative ordering of shared visible widgets actually changes,
    // or a widget is re-enabled at a specific relative position. Toggling off keeps `Status::Passive`.
    let common_prev: Vec<TopBarWidget> =
        prev.iter().copied().filter(|w| next.contains(w)).collect();
    let common_next: Vec<TopBarWidget> =
        next.iter().copied().filter(|w| prev.contains(w)).collect();
    if common_prev != common_next {
        return true;
    }
    // Also respawn if any newly added widget sits before existing ones
    next.iter().any(|w| !prev.contains(w)) && next != prev
}

fn reversed_spawn_order(cfg: &KairoConfig) -> Vec<TraySlot> {
    let mut forward = Vec::new();
    for &w in &cfg.top_bar.widgets {
        let slot = TraySlot::from_widget(w);
        if !forward.contains(&slot) {
            forward.push(slot);
        }
    }
    for &w in TopBarWidget::all() {
        let slot = TraySlot::from_widget(w);
        if !forward.contains(&slot) {
            forward.push(slot);
        }
    }
    forward.push(TraySlot::HubFallback);
    forward.reverse();
    forward
}

fn compute_any_widget_active(
    cfg: &KairoConfig,
    snap: &TelemetrySnapshot,
    gnome_extension_active: bool,
) -> bool {
    let suppress_tray_widgets = match cfg.top_bar.mode {
        TopBarMode::GnomeExtension => true,
        TopBarMode::TrayOnly => false,
        TopBarMode::Auto => gnome_extension_active,
    };
    if suppress_tray_widgets {
        return false;
    }
    cfg.top_bar.widgets.iter().any(|w| match w {
        TopBarWidget::Cpu => snap.cpu.is_some(),
        TopBarWidget::Memory => snap.memory.is_some(),
        TopBarWidget::Temperature => snap
            .thermals
            .as_ref()
            .is_some_and(|t| t.primary_celsius.is_some()),
        TopBarWidget::NetworkDown | TopBarWidget::NetworkUp => snap.network.is_some(),
        TopBarWidget::Disk => snap
            .disks
            .as_ref()
            .is_some_and(|d| d.primary_used_pct.is_some()),
        TopBarWidget::Battery => snap.power.as_ref().is_some_and(|p| !p.batteries.is_empty()),
        TopBarWidget::KeepAwake => cfg.is_enabled(kairo_core::features::KairoFeature::KeepAwake),
        TopBarWidget::MicMute => snap.mic_muted.is_some(),
        TopBarWidget::Clipboard => {
            cfg.is_enabled(kairo_core::features::KairoFeature::ClipboardHistory)
        }
    })
}

pub fn compute_slot_render(
    slot: TraySlot,
    cfg: &KairoConfig,
    snap: &TelemetrySnapshot,
    clips: &[ClipboardEntry],
    gnome_extension_active: bool,
    any_widget_active: bool,
) -> TrayRenderState {
    let suppress_tray_widgets = match cfg.top_bar.mode {
        TopBarMode::GnomeExtension => true,
        TopBarMode::TrayOnly => false,
        TopBarMode::Auto => gnome_extension_active,
    };

    let has = |w: TopBarWidget| cfg.top_bar.widgets.contains(&w);
    let order_idx = slot
        .to_widget()
        .and_then(|w| cfg.top_bar.widgets.iter().position(|x| *x == w))
        .map(|i| ((i + 1) * 10) as u32)
        .unwrap_or(200);

    let ka_active = snap.keep_awake.active;
    let mic_muted = snap.mic_muted.unwrap_or(false);
    let clip_priv = snap.clipboard_private;

    let mut active = false;
    let mut label = String::new();
    let mut guide = String::new();
    let mut icon_name = "io.github.abushyedhemel.Kairo-symbolic".to_string();
    let mut tooltip = snap.top_bar_summary.clone();

    if !suppress_tray_widgets {
        match slot {
            TraySlot::Cpu => {
                if has(TopBarWidget::Cpu)
                    && let Some(ref c) = snap.cpu
                {
                    active = true;
                    icon_name = "kairo-cpu-symbolic".to_string();
                    label = format!("{:.0}%", c.total_pct);
                    guide = "100%".to_string();
                    tooltip = format!(
                        "CPU {:.1}% · Load {:.2} {:.2}",
                        c.total_pct, c.load_avg_1m, c.load_avg_5m
                    );
                }
            }
            TraySlot::Memory => {
                if has(TopBarWidget::Memory)
                    && let Some(ref m) = snap.memory
                {
                    active = true;
                    icon_name = "kairo-ram-symbolic".to_string();
                    label = format!("{:.0}%", m.used_pct);
                    guide = "100%".to_string();
                    tooltip = format!(
                        "Memory {:.0}% ({} / {})",
                        m.used_pct,
                        kairo_core::metrics::format_bytes(m.used_bytes),
                        kairo_core::metrics::format_bytes(m.total_bytes)
                    );
                }
            }
            TraySlot::Temperature => {
                if has(TopBarWidget::Temperature)
                    && let Some(ref t) = snap.thermals
                    && let Some(c) = t.primary_celsius
                {
                    active = true;
                    icon_name = "kairo-temp-symbolic".to_string();
                    label = format_temp(c, cfg.monitor.temp_unit);
                    guide = "100°C".to_string();
                    tooltip = format!(
                        "{}: {}",
                        t.primary_label,
                        format_temp(c, cfg.monitor.temp_unit)
                    );
                }
            }
            TraySlot::NetworkDown => {
                if has(TopBarWidget::NetworkDown)
                    && let Some(ref n) = snap.network
                {
                    active = true;
                    icon_name = "kairo-down-symbolic".to_string();
                    label = format_rate(n.rx_bytes_per_sec, cfg.monitor.network_unit);
                    guide = "999.9 MB/s".to_string();
                    tooltip = format!(
                        "Download {} ({})",
                        label,
                        n.active_interface.as_deref().unwrap_or("idle")
                    );
                }
            }
            TraySlot::NetworkUp => {
                if has(TopBarWidget::NetworkUp)
                    && let Some(ref n) = snap.network
                {
                    active = true;
                    icon_name = "kairo-up-symbolic".to_string();
                    label = format_rate(n.tx_bytes_per_sec, cfg.monitor.network_unit);
                    guide = "999.9 MB/s".to_string();
                    tooltip = format!(
                        "Upload {} ({})",
                        label,
                        n.local_ipv4.as_deref().unwrap_or("no IP")
                    );
                }
            }
            TraySlot::Disk => {
                if has(TopBarWidget::Disk)
                    && let Some(ref d) = snap.disks
                    && let Some(pct) = d.primary_used_pct
                {
                    active = true;
                    icon_name = "kairo-disk-symbolic".to_string();
                    label = format!("{pct:.0}%");
                    guide = "100%".to_string();
                    tooltip = format!("Disk {}: {pct:.0}% used", d.primary_mount);
                }
            }
            TraySlot::Battery => {
                if has(TopBarWidget::Battery)
                    && let Some(ref p) = snap.power
                    && let Some(b) = p.batteries.first()
                {
                    active = true;
                    icon_name = "kairo-battery-symbolic".to_string();
                    label = format!("{:.0}%", b.capacity_pct);
                    guide = "100%".to_string();
                    tooltip = format!("Battery {:.0}% ({})", b.capacity_pct, b.status);
                }
            }
            TraySlot::KeepAwake => {
                if has(TopBarWidget::KeepAwake)
                    && cfg.is_enabled(kairo_core::features::KairoFeature::KeepAwake)
                {
                    active = true;
                    icon_name = "kairo-awake-symbolic".to_string();
                    label = if ka_active {
                        snap.keep_awake.mode_label.clone()
                    } else {
                        String::new()
                    };
                    guide = "120m".to_string();
                    tooltip = if ka_active {
                        format!("Keep Awake active ({})", snap.keep_awake.mode_label)
                    } else {
                        "Keep Awake off (click to enable 30m)".to_string()
                    };
                }
            }
            TraySlot::MicMute => {
                if has(TopBarWidget::MicMute) && snap.mic_muted.is_some() {
                    active = true;
                    icon_name = if mic_muted {
                        "kairo-mic-muted-symbolic".to_string()
                    } else {
                        "kairo-mic-symbolic".to_string()
                    };
                    label = if mic_muted {
                        "Muted".to_string()
                    } else {
                        String::new()
                    };
                    guide = "Muted".to_string();
                    tooltip = if mic_muted {
                        "Microphone MUTED (click to unmute)".to_string()
                    } else {
                        "Microphone active (click to mute)".to_string()
                    };
                }
            }
            TraySlot::Clipboard => {
                if has(TopBarWidget::Clipboard)
                    && cfg.is_enabled(kairo_core::features::KairoFeature::ClipboardHistory)
                {
                    active = true;
                    icon_name = "kairo-clipboard-symbolic".to_string();
                    label = if clip_priv {
                        "Private".to_string()
                    } else {
                        String::new()
                    };
                    guide = String::new();
                    tooltip = format!(
                        "Clipboard History ({} items{})",
                        snap.clipboard_count,
                        if clip_priv { ", Private Mode" } else { "" }
                    );
                }
            }
            TraySlot::HubFallback => {
                active = !any_widget_active;
                icon_name = "io.github.abushyedhemel.Kairo-symbolic".to_string();
                tooltip = snap.top_bar_summary.clone();
            }
        }
    } else if slot == TraySlot::HubFallback {
        active = true;
        icon_name = "io.github.abushyedhemel.Kairo-symbolic".to_string();
        tooltip = snap.top_bar_summary.clone();
    }

    TrayRenderState {
        active,
        order_idx,
        label,
        guide,
        icon_name,
        tooltip,
        keep_awake_active: ka_active,
        mic_muted,
        clipboard_private: clip_priv,
        recent_clips: if slot == TraySlot::Clipboard {
            clips.to_vec()
        } else {
            Vec::new()
        },
    }
}

fn ensure_bundled_icon_theme() -> String {
    let base = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("kairo/icon-theme");
    let hicolor = base.join("hicolor");
    let status_dir = hicolor.join("scalable/status");
    let _ = fs::create_dir_all(&status_dir);
    let _ = fs::write(hicolor.join("index.theme"), ICON_INDEX_THEME);

    let files = [
        ("kairo-cpu-symbolic.svg", SVG_CPU),
        ("kairo-ram-symbolic.svg", SVG_RAM),
        ("kairo-temp-symbolic.svg", SVG_TEMP),
        ("kairo-down-symbolic.svg", SVG_DOWN),
        ("kairo-up-symbolic.svg", SVG_UP),
        ("kairo-disk-symbolic.svg", SVG_DISK),
        ("kairo-battery-symbolic.svg", SVG_BAT),
        ("kairo-awake-symbolic.svg", SVG_AWAKE),
        ("kairo-mic-symbolic.svg", SVG_MIC),
        ("kairo-mic-muted-symbolic.svg", SVG_MIC_MUTED),
        ("kairo-clipboard-symbolic.svg", SVG_CLIP),
        ("io.github.abushyedhemel.Kairo-symbolic.svg", SVG_HUB),
    ];
    for (name, svg) in files {
        let _ = fs::write(status_dir.join(name), svg);
    }

    base.to_string_lossy().into_owned()
}

fn truncate_chars(s: &str, max: usize) -> String {
    let mut chars = s.chars();
    let out: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        format!("{out}…")
    } else {
        out
    }
}

fn render_fallback_argb_icon(slot: TraySlot) -> Icon {
    let w = 16usize;
    let h = 16usize;
    let mut data = vec![0u8; w * h * 4];
    let mut px = |x: usize, y: usize| {
        if x < w && y < h {
            let idx = (y * w + x) * 4;
            data[idx] = 240;
            data[idx + 1] = 230;
            data[idx + 2] = 234;
            data[idx + 3] = 240;
        }
    };

    match slot {
        TraySlot::Cpu => {
            for i in 3..13 {
                px(i, 3);
                px(i, 12);
                px(3, i);
                px(12, i);
            }
            for x in 6..10 {
                for y in 6..10 {
                    px(x, y);
                }
            }
        }
        TraySlot::Memory => {
            for x in 1..15 {
                px(x, 4);
                px(x, 11);
            }
            for y in 4..12 {
                px(1, y);
                px(14, y);
            }
            for x in [4, 7, 10] {
                px(x, 7);
                px(x + 1, 7);
                px(x, 8);
                px(x + 1, 8);
            }
        }
        TraySlot::Temperature => {
            for y in 2..11 {
                px(7, y);
                px(8, y);
            }
            for x in 6..10 {
                for y in 11..15 {
                    px(x, y);
                }
            }
        }
        TraySlot::NetworkDown => {
            for y in 3..12 {
                px(7, y);
                px(8, y);
            }
            for d in 1..=4 {
                px(7 - d, 12 - d);
                px(8 + d, 12 - d);
            }
        }
        TraySlot::NetworkUp => {
            for y in 4..13 {
                px(7, y);
                px(8, y);
            }
            for d in 1..=4 {
                px(7 - d, 4 + d);
                px(8 + d, 4 + d);
            }
        }
        TraySlot::Disk => {
            for x in 3..13 {
                px(x, 3);
                px(x, 10);
                px(x, 13);
            }
            for y in 3..14 {
                px(2, y);
                px(13, y);
            }
            px(10, 11);
            px(11, 11);
        }
        TraySlot::Clipboard => {
            for x in 3..13 {
                px(x, 3);
                px(x, 14);
            }
            for y in 3..15 {
                px(3, y);
                px(12, y);
            }
            for x in 6..10 {
                px(x, 1);
                px(x, 2);
            }
        }
        _ => {
            for x in 2..14 {
                px(x, 2);
                px(x, 13);
            }
            for y in 2..14 {
                px(2, y);
                px(13, y);
            }
        }
    }

    Icon {
        width: w as i32,
        height: h as i32,
        data,
    }
}
