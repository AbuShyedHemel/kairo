// SPDX-License-Identifier: GPL-3.0-or-later

use crate::dbus_api::spawn_ui_process;
use crate::state::DaemonState;
use crate::tray_icons::{MenuIcon, menu_icon_png};
use kairo_core::ai_usage::{format_plan_limits, format_tokens, format_usd};
use kairo_core::clipboard::ClipboardEntry;
use kairo_core::config::{KairoConfig, NetUnit, TempUnit, TopBarMode, TopBarWidget};
use kairo_core::metrics::{
    TelemetrySnapshot, TopBarItem, format_bytes, format_pct_fixed, format_rate,
    format_rate_compact, format_temp, format_temp_fixed,
};
use ksni::menu::{CheckmarkItem, MenuItem, StandardItem};
use ksni::{Handle, Icon, Status, ToolTip, Tray, TrayMethods};
use std::collections::HashMap;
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
const SVG_AI: &str = include_str!("../../../assets/icons/status/kairo-ai-symbolic.svg");
const SVG_AI_LIMIT: &str = include_str!("../../../assets/icons/status/kairo-ai-limit-symbolic.svg");
const SVG_HUB: &str =
    include_str!("../../../assets/icons/io.github.abushyedhemel.Kairo-symbolic.svg");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    AiUsage,
    AiLimits,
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
            TopBarWidget::AiUsage => TraySlot::AiUsage,
            TopBarWidget::AiLimits => TraySlot::AiLimits,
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
            TraySlot::AiUsage => Some(TopBarWidget::AiUsage),
            TraySlot::AiLimits => Some(TopBarWidget::AiLimits),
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
            TraySlot::AiUsage => "ai-usage",
            TraySlot::AiLimits => "ai-limits",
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
            TraySlot::AiUsage | TraySlot::AiLimits => "ai",
            TraySlot::HubFallback => "topbar",
        }
    }

    pub const fn menu_icon(&self, ka_active: bool, mic_muted: bool) -> MenuIcon {
        match self {
            TraySlot::Cpu => MenuIcon::Cpu,
            TraySlot::Memory => MenuIcon::Memory,
            TraySlot::Temperature => MenuIcon::Temperature,
            TraySlot::NetworkDown => MenuIcon::NetworkDown,
            TraySlot::NetworkUp => MenuIcon::NetworkUp,
            TraySlot::Disk => MenuIcon::Disk,
            TraySlot::Battery => MenuIcon::Battery,
            TraySlot::KeepAwake => MenuIcon::KeepAwake(ka_active),
            TraySlot::MicMute => MenuIcon::Mic(mic_muted),
            TraySlot::Clipboard => MenuIcon::Clipboard,
            TraySlot::AiUsage | TraySlot::AiLimits => MenuIcon::Ai,
            TraySlot::HubFallback => MenuIcon::Hub,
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
            TraySlot::AiUsage => "Kairo AI Usage",
            TraySlot::AiLimits => "Kairo AI Plan Limits",
            TraySlot::HubFallback => "Kairo Control Center",
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct TrayBarKey {
    pub active: bool,
    pub order_idx: u32,
    pub label: String,
    pub guide: String,
    pub icon_name: String,
    pub keep_awake_active: bool,
    pub mic_muted: bool,
    pub clipboard_private: bool,
    pub temp_unit: TempUnit,
    pub net_unit: NetUnit,
}

#[derive(Clone, Default)]
pub struct TrayRenderState {
    pub bar: TrayBarKey,
    pub tooltip: String,
    pub snap: TelemetrySnapshot,
    pub recent_clips: Vec<ClipboardEntry>,
}

#[derive(Clone)]
pub struct KairoItemTray {
    pub slot: TraySlot,
    pub state: Arc<Mutex<DaemonState>>,
    pub icon_theme_dir: String,
    pub gnome_extension_active: bool,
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
        if self.render.bar.active {
            Status::Active
        } else {
            Status::Passive
        }
    }

    fn icon_theme_path(&self) -> String {
        self.icon_theme_dir.clone()
    }

    fn icon_name(&self) -> String {
        self.render.bar.icon_name.clone()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![render_fallback_argb_icon(self.slot)]
    }

    fn x_ayatana_label(&self) -> String {
        self.render.bar.label.clone()
    }

    fn x_ayatana_label_guide(&self) -> String {
        self.render.bar.guide.clone()
    }

    fn x_ayatana_ordering_index(&self) -> u32 {
        self.render.bar.order_idx
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: self.slot.title().to_string(),
            description: self.render.tooltip.clone(),
            icon_name: self.render.bar.icon_name.clone(),
            icon_pixmap: Vec::new(),
        }
    }

    fn menu_about_to_show(&mut self) {
        self.refresh_menu_from_state();
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        match self.slot {
            TraySlot::KeepAwake => {
                let mut g = self.state.lock().unwrap();
                let st = g.toggle_keep_awake(30);
                self.render.bar.keep_awake_active = st.active;
                self.render.bar.label = if st.active {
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
                    self.render.bar.mic_muted = m;
                    self.render.bar.icon_name = if m {
                        "kairo-mic-muted-symbolic".to_string()
                    } else {
                        "kairo-mic-symbolic".to_string()
                    };
                    self.render.bar.label = if m {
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
        items.extend(self.build_primary_detail_items());

        let secondary = self.build_other_metric_items();
        if !secondary.is_empty() && self.slot != TraySlot::Clipboard {
            items.push(MenuItem::Separator);
            items.extend(secondary);
        }

        items.push(MenuItem::Separator);

        if self.slot != TraySlot::Clipboard {
            let clip_status = if self.render.bar.clipboard_private {
                format!("{} items · Private", self.render.snap.clipboard_count)
            } else {
                format!("{} items", self.render.snap.clipboard_count)
            };
            items.push(open_tab_item(
                format!("Clipboard History — {clip_status}"),
                MenuIcon::Clipboard,
                "clipboard",
            ));
        }

        items.push(open_tab_item(
            format_audio_summary(&self.render.snap, self.render.bar.mic_muted),
            MenuIcon::Audio,
            "mixer",
        ));
        items.push(open_tab_item(
            format_energy_summary(&self.render.snap),
            MenuIcon::Brightness,
            "energy",
        ));
        items.push(open_tab_item(
            "Snippets, Scratchpad & Cleaner".to_string(),
            MenuIcon::Tools,
            "tools",
        ));
        items.push(MenuItem::Separator);

        let st_ka = self.state.clone();
        let notify_ka = self.tray_notify.clone();
        let ka_state = if self.render.bar.keep_awake_active {
            format!("Active ({})", self.render.snap.keep_awake.mode_label)
        } else {
            "Off".to_string()
        };
        items.push(MenuItem::Checkmark(CheckmarkItem {
            label: format!("Keep Awake (30 min) — {ka_state}"),
            checked: self.render.bar.keep_awake_active,
            icon_data: menu_icon_png(MenuIcon::KeepAwake(self.render.bar.keep_awake_active)),
            activate: Box::new(move |this: &mut Self| {
                {
                    let mut g = st_ka.lock().unwrap();
                    let _ = g.toggle_keep_awake(30);
                }
                this.refresh_menu_from_state();
                notify_ka.notify_one();
            }),
            ..Default::default()
        }));

        let st_mic = self.state.clone();
        let notify_mic = self.tray_notify.clone();
        let mic_state = if self.render.bar.mic_muted {
            "Muted"
        } else {
            "Active"
        };
        items.push(MenuItem::Checkmark(CheckmarkItem {
            label: format!("Mute Microphone — {mic_state}"),
            checked: self.render.bar.mic_muted,
            icon_data: menu_icon_png(MenuIcon::Mic(self.render.bar.mic_muted)),
            activate: Box::new(move |this: &mut Self| {
                {
                    use kairo_platform::AudioBackend;
                    let mut g = st_mic.lock().unwrap();
                    if let Ok(m) = g.audio.toggle_mic_mute() {
                        g.cached_mic_muted = Some(m);
                        g.snapshot.mic_muted = Some(m);
                    }
                }
                this.refresh_menu_from_state();
                notify_mic.notify_one();
            }),
            ..Default::default()
        }));

        items.push(MenuItem::Separator);

        if let Some(widget) = self.slot.to_widget() {
            let st_hide = self.state.clone();
            let notify_hide = self.tray_notify.clone();
            let trimmed_val = self.render.bar.label.trim().replace('\u{2007}', "");
            let hide_name = if trimmed_val.is_empty() {
                widget.label().to_string()
            } else {
                format!("{} ({trimmed_val})", widget.label())
            };
            items.push(MenuItem::Standard(StandardItem {
                label: format!("Hide {hide_name} from Top Bar"),
                icon_data: menu_icon_png(MenuIcon::Hide),
                activate: Box::new(move |this: &mut Self| {
                    let mut g = st_hide.lock().unwrap();
                    g.config.top_bar.widgets.retain(|w| *w != widget);
                    let _ = g.config.save_atomic(&g.config_path);
                    this.render.bar.active = false;
                    notify_hide.notify_one();
                }),
                ..Default::default()
            }));
        }

        items.push(open_tab_item(
            "Configure Top Bar Items…".to_string(),
            MenuIcon::Settings,
            "topbar",
        ));
        items.push(open_tab_item(
            "Features Hub & Settings".to_string(),
            MenuIcon::Settings,
            "settings",
        ));

        let tx = self.shutdown_tx.clone();
        items.push(MenuItem::Standard(StandardItem {
            label: "Quit Kairo Daemon".to_string(),
            icon_data: menu_icon_png(MenuIcon::Quit),
            activate: Box::new(move |_| {
                let _ = tx.send(true);
            }),
            ..Default::default()
        }));

        items
    }
}

impl KairoItemTray {
    fn refresh_menu_from_state(&mut self) {
        let g = self.state.lock().unwrap();
        let clips = if self.slot == TraySlot::Clipboard {
            g.clipboard.query("", false, 6).unwrap_or_default()
        } else {
            Vec::new()
        };
        let gnome_ext = self.gnome_extension_active || g.extension_clipboard_active;
        let any_active = compute_any_widget_active(&g.config, &g.snapshot, gnome_ext);
        self.render = compute_slot_render(
            self.slot,
            &g.config,
            &g.snapshot,
            &clips,
            gnome_ext,
            any_active,
        );
    }

    fn build_primary_detail_items(&self) -> Vec<MenuItem<Self>> {
        let mut out = Vec::new();
        let snap = &self.render.snap;
        let tab = self.slot.default_tab();

        match self.slot {
            TraySlot::Cpu => {
                if let Some(ref c) = snap.cpu {
                    let freq = c
                        .freq_mhz
                        .map(|m| format!(" · {:.2} GHz", m as f32 / 1000.0))
                        .unwrap_or_default();
                    out.push(open_tab_item(
                        format!(
                            "CPU Usage: {:.1}% · {} cores{freq}",
                            c.total_pct, c.core_count
                        ),
                        MenuIcon::Cpu,
                        tab,
                    ));
                    out.push(open_tab_item(
                        format!(
                            "Load Average: {:.2} · {:.2} · {:.2}",
                            c.load_avg_1m, c.load_avg_5m, c.load_avg_15m
                        ),
                        MenuIcon::Cpu,
                        tab,
                    ));
                }
            }
            TraySlot::Memory => {
                if let Some(ref m) = snap.memory {
                    out.push(open_tab_item(
                        format!(
                            "Memory: {:.0}% · {} / {} ({})",
                            m.used_pct,
                            format_bytes(m.used_bytes),
                            format_bytes(m.total_bytes),
                            m.pressure_label()
                        ),
                        MenuIcon::Memory,
                        tab,
                    ));
                    let swap = if m.swap_total_bytes > 0 {
                        format!(
                            " · Swap: {} / {}",
                            format_bytes(m.swap_used_bytes),
                            format_bytes(m.swap_total_bytes)
                        )
                    } else {
                        String::new()
                    };
                    out.push(open_tab_item(
                        format!("Available: {}{swap}", format_bytes(m.available_bytes)),
                        MenuIcon::Memory,
                        tab,
                    ));
                }
            }
            TraySlot::Temperature => {
                if let Some(ref th) = snap.thermals {
                    if let Some(c) = th.primary_celsius {
                        out.push(open_tab_item(
                            format!(
                                "{}: {}",
                                th.primary_label,
                                format_temp(c, self.render.bar.temp_unit)
                            ),
                            MenuIcon::Temperature,
                            tab,
                        ));
                    }
                    for sensor in th
                        .sensors
                        .iter()
                        .filter(|s| s.label != th.primary_label)
                        .take(2)
                    {
                        out.push(open_tab_item(
                            format!(
                                "{}: {}",
                                sensor.label,
                                format_temp(sensor.celsius, self.render.bar.temp_unit)
                            ),
                            MenuIcon::Temperature,
                            tab,
                        ));
                    }
                    if let Some(fan) = th.fans.first() {
                        out.push(open_tab_item(
                            format!("{}: {} RPM", fan.label, fan.rpm),
                            MenuIcon::Temperature,
                            tab,
                        ));
                    }
                }
            }
            TraySlot::NetworkDown | TraySlot::NetworkUp => {
                if let Some(ref n) = snap.network {
                    out.push(open_tab_item(
                        format!(
                            "Download: {} · Session {}",
                            format_rate(n.rx_bytes_per_sec, self.render.bar.net_unit),
                            format_bytes(n.session_rx_bytes)
                        ),
                        MenuIcon::NetworkDown,
                        tab,
                    ));
                    out.push(open_tab_item(
                        format!(
                            "Upload: {} · Session {}",
                            format_rate(n.tx_bytes_per_sec, self.render.bar.net_unit),
                            format_bytes(n.session_tx_bytes)
                        ),
                        MenuIcon::NetworkUp,
                        tab,
                    ));
                    if n.active_interface.is_some() || n.local_ipv4.is_some() {
                        out.push(open_tab_item(
                            format!(
                                "Interface: {} · {}",
                                n.active_interface.as_deref().unwrap_or("idle"),
                                n.local_ipv4.as_deref().unwrap_or("No IPv4")
                            ),
                            MenuIcon::Settings,
                            tab,
                        ));
                    }
                }
            }
            TraySlot::Disk => {
                if let Some(ref d) = snap.disks {
                    if d.volumes.is_empty() {
                        if let Some(pct) = d.primary_used_pct {
                            out.push(open_tab_item(
                                format!("Disk ({}): {pct:.0}% used", d.primary_mount),
                                MenuIcon::Disk,
                                tab,
                            ));
                        }
                    } else {
                        for vol in d.volumes.iter().take(3) {
                            out.push(open_tab_item(
                                format!(
                                    "Disk ({}): {:.0}% · {} / {}",
                                    vol.mount_point,
                                    vol.used_pct,
                                    format_bytes(vol.used_bytes),
                                    format_bytes(vol.total_bytes)
                                ),
                                MenuIcon::Disk,
                                tab,
                            ));
                        }
                    }
                }
            }
            TraySlot::Battery => {
                if let Some(ref p) = snap.power
                    && let Some(b) = p.batteries.first()
                {
                    let watts = b
                        .power_watts
                        .map(|w| format!(" · {w:.1} W"))
                        .unwrap_or_default();
                    out.push(open_tab_item(
                        format!("Battery: {:.0}% ({}{watts})", b.capacity_pct, b.status),
                        MenuIcon::Battery,
                        tab,
                    ));
                    let eta = b
                        .time_remaining_mins
                        .map(|m| format!("{}h {}m remaining", m / 60, m % 60))
                        .unwrap_or_else(|| "Calculating ETA".to_string());
                    let ac = match p.ac_online {
                        Some(true) => "AC Online",
                        Some(false) => "On Battery",
                        None => "Power Status",
                    };
                    out.push(open_tab_item(
                        format!("{eta} · {ac}"),
                        MenuIcon::Brightness,
                        tab,
                    ));
                }
            }
            TraySlot::KeepAwake => {
                let status = if self.render.bar.keep_awake_active {
                    format!("Keep Awake: Active ({})", snap.keep_awake.mode_label)
                } else {
                    "Keep Awake: Off".to_string()
                };
                out.push(open_tab_item(
                    status,
                    MenuIcon::KeepAwake(self.render.bar.keep_awake_active),
                    tab,
                ));
            }
            TraySlot::MicMute => {
                let status = if self.render.bar.mic_muted {
                    "Microphone: Muted"
                } else {
                    "Microphone: Active"
                };
                out.push(open_tab_item(
                    status.to_string(),
                    MenuIcon::Mic(self.render.bar.mic_muted),
                    tab,
                ));
            }
            TraySlot::AiUsage => {
                if let Some(ref ai) = snap.ai_usage {
                    out.push(open_tab_item(
                        format!(
                            "AI today: {} · {} tokens",
                            format_usd(ai.today_cost_usd),
                            format_tokens(ai.today_tokens)
                        ),
                        MenuIcon::Ai,
                        tab,
                    ));
                    let status = if ai.active {
                        "Claude Code active now"
                    } else {
                        "Claude Code idle"
                    };
                    out.push(open_tab_item(
                        format!(
                            "Last 7 days: {} · {status}",
                            format_usd(ai.last_7_days_cost_usd)
                        ),
                        MenuIcon::Ai,
                        tab,
                    ));
                }
            }
            TraySlot::AiLimits => {
                if let Some(ref ai) = snap.ai_usage {
                    let pct = |v: Option<f64>| {
                        v.map_or("unknown".to_string(), |p| format!("{p:.0}% used"))
                    };
                    out.push(open_tab_item(
                        format!("5-hour limit: {}", pct(ai.five_hour_pct)),
                        MenuIcon::Ai,
                        tab,
                    ));
                    out.push(open_tab_item(
                        format!("Weekly limit: {}", pct(ai.seven_day_pct)),
                        MenuIcon::Ai,
                        tab,
                    ));
                }
            }
            TraySlot::Clipboard => {
                let priv_tag = if self.render.bar.clipboard_private {
                    " · Private Mode"
                } else {
                    ""
                };
                out.push(open_tab_item(
                    format!("Clipboard: {} items{priv_tag}", snap.clipboard_count),
                    MenuIcon::Clipboard,
                    tab,
                ));
                out.push(MenuItem::Separator);
                if self.render.recent_clips.is_empty() {
                    out.push(MenuItem::Standard(StandardItem {
                        label: "Clipboard history empty".to_string(),
                        enabled: false,
                        icon_data: menu_icon_png(MenuIcon::Clipboard),
                        ..Default::default()
                    }));
                } else {
                    for clip in &self.render.recent_clips {
                        let prefix = if clip.pinned { "★ " } else { "" };
                        let short = truncate_chars(&clip.preview, 42);
                        let id = clip.id;
                        let st = self.state.clone();
                        out.push(MenuItem::Standard(StandardItem {
                            label: format!("{prefix}{short}"),
                            icon_data: menu_icon_png(MenuIcon::Clipboard),
                            activate: Box::new(move |_| {
                                let mut g = st.lock().unwrap();
                                let _ = g.select_clipboard_item(id, false);
                            }),
                            ..Default::default()
                        }));
                    }
                }
                out.push(MenuItem::Separator);
                let st_priv = self.state.clone();
                let notify_priv = self.tray_notify.clone();
                out.push(MenuItem::Checkmark(CheckmarkItem {
                    label: "Private Clipboard Mode".to_string(),
                    checked: self.render.bar.clipboard_private,
                    icon_data: menu_icon_png(MenuIcon::Settings),
                    activate: Box::new(move |this: &mut Self| {
                        {
                            let mut g = st_priv.lock().unwrap();
                            let next = !g.config.clipboard.private_mode;
                            g.config.clipboard.private_mode = next;
                            g.snapshot.clipboard_private = next;
                            let _ = g.config.save_atomic(&g.config_path);
                        }
                        this.refresh_menu_from_state();
                        notify_priv.notify_one();
                    }),
                    ..Default::default()
                }));
                out.push(open_tab_item(
                    "Open Clipboard History".to_string(),
                    MenuIcon::Clipboard,
                    "clipboard",
                ));
            }
            TraySlot::HubFallback => {
                out.push(open_tab_item(
                    format!("Kairo — {}", self.render.tooltip),
                    MenuIcon::Hub,
                    "system",
                ));
            }
        }

        if out.is_empty() {
            out.push(open_tab_item(
                self.render.tooltip.clone(),
                self.slot
                    .menu_icon(self.render.bar.keep_awake_active, self.render.bar.mic_muted),
                tab,
            ));
        }

        out
    }

    fn build_other_metric_items(&self) -> Vec<MenuItem<Self>> {
        let mut out = Vec::new();
        let snap = &self.render.snap;

        if self.slot != TraySlot::Cpu
            && let Some(ref c) = snap.cpu
        {
            out.push(open_tab_item(
                format!("CPU: {:.1}% (Load {:.2})", c.total_pct, c.load_avg_1m),
                MenuIcon::Cpu,
                "system",
            ));
        }
        if self.slot != TraySlot::Memory
            && let Some(ref m) = snap.memory
        {
            out.push(open_tab_item(
                format!(
                    "RAM: {:.0}% ({} / {})",
                    m.used_pct,
                    format_bytes(m.used_bytes),
                    format_bytes(m.total_bytes)
                ),
                MenuIcon::Memory,
                "system",
            ));
        }
        if self.slot != TraySlot::Temperature
            && let Some(ref th) = snap.thermals
            && let Some(c) = th.primary_celsius
        {
            out.push(open_tab_item(
                format!(
                    "Temp ({}): {}",
                    th.primary_label,
                    format_temp(c, self.render.bar.temp_unit)
                ),
                MenuIcon::Temperature,
                "system",
            ));
        }
        if !matches!(self.slot, TraySlot::NetworkDown | TraySlot::NetworkUp)
            && let Some(ref n) = snap.network
        {
            out.push(open_tab_item(
                format!(
                    "Download: {}",
                    format_rate(n.rx_bytes_per_sec, self.render.bar.net_unit)
                ),
                MenuIcon::NetworkDown,
                "system",
            ));
            out.push(open_tab_item(
                format!(
                    "Upload: {}",
                    format_rate(n.tx_bytes_per_sec, self.render.bar.net_unit)
                ),
                MenuIcon::NetworkUp,
                "system",
            ));
        }
        if self.slot != TraySlot::Disk
            && let Some(ref d) = snap.disks
            && let Some(pct) = d.primary_used_pct
        {
            out.push(open_tab_item(
                format!("Disk ({}): {pct:.0}%", d.primary_mount),
                MenuIcon::Disk,
                "system",
            ));
        }
        if self.slot != TraySlot::Battery
            && let Some(ref p) = snap.power
            && let Some(b) = p.batteries.first()
        {
            out.push(open_tab_item(
                format!("Battery: {:.0}% ({})", b.capacity_pct, b.status),
                MenuIcon::Battery,
                "energy",
            ));
        }
        if !matches!(self.slot, TraySlot::AiUsage | TraySlot::AiLimits)
            && let Some(ref ai) = snap.ai_usage
        {
            let limits = format_plan_limits(ai.five_hour_pct, ai.seven_day_pct)
                .map(|l| format!(" · {l}"))
                .unwrap_or_default();
            out.push(open_tab_item(
                format!("AI today: {}{limits}", format_usd(ai.today_cost_usd)),
                MenuIcon::Ai,
                "ai",
            ));
        }

        out
    }
}

fn open_tab_item(label: String, icon: MenuIcon, tab: &'static str) -> MenuItem<KairoItemTray> {
    MenuItem::Standard(StandardItem {
        label,
        icon_data: menu_icon_png(icon),
        activate: Box::new(move |_| {
            let _ = spawn_ui_process(tab);
        }),
        ..Default::default()
    })
}

fn format_audio_summary(snap: &TelemetrySnapshot, mic_muted: bool) -> String {
    let out_str = match (snap.audio_muted, snap.audio_volume_pct) {
        (Some(true), _) => "Vol Muted".to_string(),
        (_, Some(v)) => format!("Vol {v}%"),
        _ => "Mixer".to_string(),
    };
    let mic_str = if mic_muted { "Mic Muted" } else { "Mic On" };
    format!("Audio Mixer — {out_str} · {mic_str}")
}

fn format_energy_summary(snap: &TelemetrySnapshot) -> String {
    let mut parts = Vec::new();
    if let Some(b) = snap.brightness_pct {
        parts.push(format!("Brightness {b}%"));
    }
    if let Some(bat) = snap.power.as_ref().and_then(|p| p.batteries.first()) {
        parts.push(format!("Bat {:.0}%", bat.capacity_pct));
    }
    if snap.keep_awake.active {
        parts.push(format!("Awake {}", snap.keep_awake.mode_label));
    }
    if parts.is_empty() {
        "Energy & Brightness".to_string()
    } else {
        format!("Energy & Brightness — {}", parts.join(" · "))
    }
}

pub struct TrayCluster {
    handles: Vec<(TraySlot, Handle<KairoItemTray>)>,
    last_bars: HashMap<TraySlot, TrayBarKey>,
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
            last_bars: HashMap::new(),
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
        self.last_bars.clear();

        for slot in order {
            let render = compute_slot_render(
                slot,
                cfg,
                snap,
                clips,
                self.gnome_extension_active,
                any_active,
            );
            let bar = render.bar.clone();
            let tray = KairoItemTray {
                slot,
                state: state.clone(),
                icon_theme_dir: self.icon_theme_dir.clone(),
                gnome_extension_active: self.gnome_extension_active,
                render,
                shutdown_tx: shutdown_tx.clone(),
                tray_notify: self.tray_notify.clone(),
            };
            if let Ok(handle) = tray.assume_sni_available(true).spawn().await {
                self.last_bars.insert(slot, bar);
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
            let (next_bar, next_tooltip) =
                compute_slot_bar(*slot, cfg, snap, self.gnome_extension_active, any_active);
            // Skip D-Bus updates for slots whose top-bar state hasn't changed;
            // menu rows refresh on-demand in `menu_about_to_show()` when opened.
            if self.last_bars.get(slot) == Some(&next_bar) {
                continue;
            }
            self.last_bars.insert(*slot, next_bar.clone());
            let _ = handle
                .update(move |t| {
                    t.render.bar = next_bar;
                    t.render.tooltip = next_tooltip;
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
        TopBarWidget::AiUsage => snap.ai_usage.is_some(),
        TopBarWidget::AiLimits => snap
            .ai_usage
            .as_ref()
            .is_some_and(|a| a.five_hour_pct.is_some() || a.seven_day_pct.is_some()),
    })
}

fn compute_slot_bar(
    slot: TraySlot,
    cfg: &KairoConfig,
    snap: &TelemetrySnapshot,
    gnome_extension_active: bool,
    any_widget_active: bool,
) -> (TrayBarKey, String) {
    let suppress_tray_widgets = match cfg.top_bar.mode {
        TopBarMode::GnomeExtension => true,
        TopBarMode::TrayOnly => false,
        TopBarMode::Auto => gnome_extension_active,
    };
    slot_bar(slot, cfg, snap, suppress_tray_widgets, any_widget_active)
}

/// The visible top-bar items in config order, formatted as the tray would show them.
/// Sent in every snapshot so the GNOME extension can draw items it does not know.
pub fn top_bar_items(cfg: &KairoConfig, snap: &TelemetrySnapshot) -> Vec<TopBarItem> {
    let icon_dir = bundled_status_dir();
    cfg.top_bar
        .widgets
        .iter()
        .filter_map(|&w| {
            let slot = TraySlot::from_widget(w);
            let (bar, tooltip) = slot_bar(slot, cfg, snap, false, true);
            if !bar.active {
                return None;
            }
            Some(TopBarItem {
                id: w.id().to_string(),
                icon_path: icon_dir
                    .join(format!("{}.svg", bar.icon_name))
                    .display()
                    .to_string(),
                icon: bar.icon_name,
                text: bar.label.trim().to_string(),
                tooltip,
                tab: slot.default_tab().to_string(),
                style: item_style(w, snap).to_string(),
            })
        })
        .collect()
}

fn item_style(w: TopBarWidget, snap: &TelemetrySnapshot) -> &'static str {
    match w {
        TopBarWidget::KeepAwake if snap.keep_awake.active => "active",
        TopBarWidget::MicMute if snap.mic_muted == Some(true) => "alert",
        TopBarWidget::Clipboard if snap.clipboard_private => "private",
        TopBarWidget::AiUsage if snap.ai_usage.as_ref().is_some_and(|a| a.active) => "ai",
        TopBarWidget::AiLimits => match snap.ai_usage.as_ref() {
            Some(a)
                if a.five_hour_pct
                    .unwrap_or(0.0)
                    .max(a.seven_day_pct.unwrap_or(0.0))
                    >= 90.0 =>
            {
                "alert"
            }
            _ => "ai",
        },
        _ => "",
    }
}

fn slot_bar(
    slot: TraySlot,
    cfg: &KairoConfig,
    snap: &TelemetrySnapshot,
    suppress_tray_widgets: bool,
    any_widget_active: bool,
) -> (TrayBarKey, String) {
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
                    label = format_pct_fixed(c.total_pct);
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
                    label = format_pct_fixed(m.used_pct);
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
                    label = format_temp_fixed(c, cfg.monitor.temp_unit);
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
                    label = format_rate_compact(n.rx_bytes_per_sec, cfg.monitor.network_unit);
                    guide = "999.9 M/s".to_string();
                    tooltip = format!(
                        "Download {} ({})",
                        format_rate(n.rx_bytes_per_sec, cfg.monitor.network_unit),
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
                    label = format_rate_compact(n.tx_bytes_per_sec, cfg.monitor.network_unit);
                    guide = "999.9 M/s".to_string();
                    tooltip = format!(
                        "Upload {} ({})",
                        format_rate(n.tx_bytes_per_sec, cfg.monitor.network_unit),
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
                    label = format_pct_fixed(pct);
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
                    label = format_pct_fixed(b.capacity_pct);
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
            TraySlot::AiUsage => {
                if has(TopBarWidget::AiUsage)
                    && let Some(ref ai) = snap.ai_usage
                {
                    active = true;
                    icon_name = "kairo-ai-symbolic".to_string();
                    label = format_usd(ai.today_cost_usd);
                    guide = "$00.00".to_string();
                    tooltip = format!(
                        "AI usage today: {} · {} tokens · {} requests (estimated at API prices)",
                        format_usd(ai.today_cost_usd),
                        format_tokens(ai.today_tokens),
                        ai.today_requests
                    );
                }
            }
            TraySlot::AiLimits => {
                if has(TopBarWidget::AiLimits)
                    && let Some(ref ai) = snap.ai_usage
                    && let Some(text) = format_plan_limits(ai.five_hour_pct, ai.seven_day_pct)
                {
                    active = true;
                    icon_name = "kairo-ai-limit-symbolic".to_string();
                    label = text;
                    guide = "5h 100% · Wk 100%".to_string();
                    tooltip = "Claude plan limits used: rolling 5-hour window and weekly (from the Claude desktop app)".to_string();
                }
            }
            TraySlot::HubFallback => {
                active = !any_widget_active;
                icon_name = "io.github.abushyedhemel.Kairo-symbolic".to_string();
                tooltip = snap.top_bar_summary.clone();
            }
        }
    }
    // With the GNOME extension drawing the top bar, every tray item stays hidden,
    // including the Control Center fallback: the extension has its own menu.

    (
        TrayBarKey {
            active,
            order_idx,
            label,
            guide,
            icon_name,
            keep_awake_active: ka_active,
            mic_muted,
            clipboard_private: clip_priv,
            temp_unit: cfg.monitor.temp_unit,
            net_unit: cfg.monitor.network_unit,
        },
        tooltip,
    )
}

pub fn compute_slot_render(
    slot: TraySlot,
    cfg: &KairoConfig,
    snap: &TelemetrySnapshot,
    clips: &[ClipboardEntry],
    gnome_extension_active: bool,
    any_widget_active: bool,
) -> TrayRenderState {
    let (bar, tooltip) =
        compute_slot_bar(slot, cfg, snap, gnome_extension_active, any_widget_active);
    TrayRenderState {
        bar,
        tooltip,
        snap: snap.clone(),
        recent_clips: if slot == TraySlot::Clipboard {
            clips.to_vec()
        } else {
            Vec::new()
        },
    }
}

fn bundled_icon_base() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("kairo/icon-theme")
}

/// Where the daemon writes its status icons (one SVG per icon name).
fn bundled_status_dir() -> PathBuf {
    bundled_icon_base().join("hicolor/scalable/status")
}

fn ensure_bundled_icon_theme() -> String {
    let base = bundled_icon_base();
    let hicolor = base.join("hicolor");
    let status_dir = bundled_status_dir();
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
        ("kairo-ai-symbolic.svg", SVG_AI),
        ("kairo-ai-limit-symbolic.svg", SVG_AI_LIMIT),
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
