// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::Result;
use chrono::Utc;
use kairo_core::ai_usage::{format_plan_limits, format_usd};
use kairo_core::clipboard::ClipboardStore;
use kairo_core::config::{KairoConfig, TopBarWidget};
use kairo_core::features::{FeaturePreset, KairoFeature, preset_feature_map};
use kairo_core::metrics::{
    AudioState, CapabilityReport, CleanerTarget, ColorPickResult, DisplayMonitor, KeepAwakeStatus,
    ListeningPort, ProcessInfo, QuickToggleState, TelemetrySnapshot, format_rate, format_temp,
};
use kairo_core::scratchpad::{ScratchpadNote, ScratchpadStore};
use kairo_core::snippets::{Snippet, SnippetStore, expand_snippet};
use kairo_platform::{
    AudioBackend, DisplayBackend, PowerAndToolsBackend, ProcessBackend, TelemetryBackend,
};
use kairo_platform_linux::{
    LinuxAudioBackend, LinuxDisplayBackend, LinuxPowerAndTools, LinuxProcessBackend, LinuxTelemetry,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};
use tracing::warn;

pub struct DaemonState {
    pub config: KairoConfig,
    pub config_path: PathBuf,
    pub telemetry: LinuxTelemetry,
    pub clipboard: ClipboardStore,
    pub snippets: SnippetStore,
    pub scratchpad: ScratchpadStore,
    pub processes: LinuxProcessBackend,
    pub audio: LinuxAudioBackend,
    pub display: LinuxDisplayBackend,
    pub tools: LinuxPowerAndTools,
    pub snapshot: TelemetrySnapshot,
    pub keep_awake_cookie: Option<u32>,
    pub keep_awake_until: Option<Instant>,
    pub keep_awake_mode_label: String,
    pub last_set_clipboard: Option<String>,
    pub alert_cooldowns: HashMap<&'static str, Instant>,
    pub last_auto_clear_check: Instant,
    pub cached_mic_muted: Option<bool>,
    pub cached_audio_volume_pct: Option<u32>,
    pub cached_audio_muted: Option<bool>,
    pub cached_brightness_pct: Option<u32>,
    pub last_mic_probe: Instant,
    pub last_display_probe: Instant,
    pub extension_clipboard_active: bool,
    pub ai_usage: crate::ai_usage_worker::AiUsageWorker,
}

impl DaemonState {
    pub fn load() -> Result<Self> {
        let config_path = KairoConfig::default_config_path();
        let data_dir = KairoConfig::default_data_dir();
        let config = KairoConfig::load_or_default(&config_path);
        let clipboard = ClipboardStore::open(&data_dir)?;
        let snippets = SnippetStore::load_or_init(&data_dir)?;
        let scratchpad = ScratchpadStore::open(&data_dir)?;
        let clipboard_count = clipboard.count().unwrap_or(0);

        let mut st = Self {
            config,
            config_path,
            telemetry: LinuxTelemetry::new(),
            clipboard,
            snippets,
            scratchpad,
            processes: LinuxProcessBackend::new(),
            audio: LinuxAudioBackend::new(),
            display: LinuxDisplayBackend::new(),
            tools: LinuxPowerAndTools::new(),
            snapshot: TelemetrySnapshot::default(),
            keep_awake_cookie: None,
            keep_awake_until: None,
            keep_awake_mode_label: "Off".to_string(),
            last_set_clipboard: None,
            alert_cooldowns: HashMap::new(),
            last_auto_clear_check: Instant::now(),
            cached_mic_muted: None,
            cached_audio_volume_pct: None,
            cached_audio_muted: None,
            cached_brightness_pct: None,
            last_mic_probe: Instant::now() - Duration::from_secs(60),
            last_display_probe: Instant::now() - Duration::from_secs(60),
            extension_clipboard_active: false,
            ai_usage: Default::default(),
        };
        st.snapshot.clipboard_count = clipboard_count;
        st.snapshot.clipboard_private = st.config.clipboard.private_mode;
        Ok(st)
    }

    pub fn tick_sample(&mut self) -> TelemetrySnapshot {
        let hist = self.config.monitor.history_len;

        let cpu = if self.config.is_enabled(KairoFeature::MonitorCpu) {
            self.telemetry.sample_cpu(hist).ok()
        } else {
            None
        };

        let memory = if self.config.is_enabled(KairoFeature::MonitorMemory) {
            self.telemetry.sample_memory(hist).ok()
        } else {
            None
        };

        let thermals = if self.config.is_enabled(KairoFeature::MonitorTemperature) {
            self.telemetry
                .sample_thermals(self.config.monitor.preferred_temp_sensor.as_deref())
                .ok()
        } else {
            None
        };

        let network = if self.config.is_enabled(KairoFeature::MonitorNetwork) {
            self.telemetry
                .sample_network(
                    self.config.monitor.network_filter_virtual,
                    self.config.monitor.include_public_ip,
                )
                .ok()
        } else {
            None
        };

        let disks = if self.config.is_enabled(KairoFeature::MonitorDisk) {
            self.telemetry
                .sample_disks(&self.config.monitor.disk_mount)
                .ok()
        } else {
            None
        };

        let power = if self.config.is_enabled(KairoFeature::MonitorPower) {
            self.telemetry.sample_power().ok()
        } else {
            None
        };

        // Keep Awake countdown expiration
        if let Some(until) = self.keep_awake_until
            && Instant::now() >= until
        {
            self.stop_keep_awake();
        }

        let keep_awake = KeepAwakeStatus {
            active: self.keep_awake_cookie.is_some(),
            remaining_seconds: self
                .keep_awake_until
                .map(|u| u.saturating_duration_since(Instant::now()).as_secs()),
            mode_label: if self.keep_awake_cookie.is_some() {
                if let Some(u) = self.keep_awake_until {
                    let rem = u.saturating_duration_since(Instant::now()).as_secs();
                    format!("{}m", rem.div_ceil(60))
                } else {
                    self.keep_awake_mode_label.clone()
                }
            } else {
                "Off".to_string()
            },
        };

        // Lightweight periodic audio volume & mic mute probe (every 6s when enabled)
        if self.config.is_enabled(KairoFeature::MicMute)
            || self.config.is_enabled(KairoFeature::SoundMixer)
        {
            if self.last_mic_probe.elapsed() >= Duration::from_secs(6) {
                self.last_mic_probe = Instant::now();
                if let Some((vol, sink_muted, mic_muted)) = self.audio.probe_defaults() {
                    self.cached_mic_muted = Some(mic_muted);
                    self.cached_audio_volume_pct = Some((vol * 100.0).round().max(0.0) as u32);
                    self.cached_audio_muted = Some(sink_muted);
                }
            }
        } else {
            self.cached_mic_muted = None;
            self.cached_audio_volume_pct = None;
            self.cached_audio_muted = None;
        }

        // Fast sysfs-only display brightness probe (every 3s, zero subprocesses)
        if self.config.is_enabled(KairoFeature::DisplayBrightness) {
            if self.last_display_probe.elapsed() >= Duration::from_secs(3) {
                self.last_display_probe = Instant::now();
                if let Ok(monitors) = self.display.list_monitors(false) {
                    self.cached_brightness_pct = monitors.first().map(|m| m.brightness_pct);
                }
            }
        } else {
            self.cached_brightness_pct = None;
        }

        // Auto-clear old clipboard entries when configured
        if self.config.is_enabled(KairoFeature::AutoClearClipboard)
            && self.last_auto_clear_check.elapsed() >= Duration::from_secs(30)
        {
            self.last_auto_clear_check = Instant::now();
            if let Some(mins) = self.config.clipboard.auto_clear_minutes {
                let _ = self.clipboard.prune_older_than_minutes(mins);
            }
        }

        let clipboard_count = if self.config.is_enabled(KairoFeature::ClipboardHistory) {
            self.clipboard.count().unwrap_or(0)
        } else {
            0
        };

        let ai_enabled = self.config.is_enabled(KairoFeature::AiUsage);
        self.ai_usage
            .configure(ai_enabled, self.config.ai_usage.refresh_interval());
        let now_ms = Utc::now().timestamp_millis();
        let ai_usage = if ai_enabled {
            self.ai_usage.latest().map(|s| s.brief(now_ms))
        } else {
            None
        };

        let mut snap = TelemetrySnapshot {
            timestamp_ms: now_ms,
            cpu,
            memory,
            thermals,
            network,
            disks,
            power,
            keep_awake,
            mic_muted: if self.config.is_enabled(KairoFeature::MicMute) {
                self.cached_mic_muted
            } else {
                None
            },
            audio_volume_pct: self.cached_audio_volume_pct,
            audio_muted: self.cached_audio_muted,
            brightness_pct: self.cached_brightness_pct,
            clipboard_count,
            clipboard_private: self.config.clipboard.private_mode,
            top_bar_summary: String::new(),
            top_bar_items: Vec::new(),
            ai_usage,
        };

        snap.top_bar_summary = build_top_bar_summary(&self.config, &snap);
        snap.top_bar_items = crate::tray::top_bar_items(&self.config, &snap);
        self.evaluate_alerts(&snap);
        self.snapshot = snap.clone();
        snap
    }

    fn evaluate_alerts(&mut self, snap: &TelemetrySnapshot) {
        if !self.config.is_enabled(KairoFeature::SystemAlerts) || !self.config.alerts.enabled {
            return;
        }
        let cooldown = Duration::from_secs(self.config.alerts.cooldown_seconds.max(30));

        if let Some(ref cpu) = snap.cpu
            && cpu.total_pct >= self.config.alerts.cpu_threshold_pct
        {
            self.maybe_notify(
                "cpu",
                cooldown,
                "High CPU Usage",
                &format!("CPU utilization reached {:.0}%", cpu.total_pct),
            );
        }
        if let Some(ref th) = snap.thermals
            && let Some(c) = th.primary_celsius
            && c >= self.config.alerts.temp_threshold_c
        {
            self.maybe_notify(
                "temp",
                cooldown,
                "High Temperature",
                &format!("{} reached {:.0}°C", th.primary_label, c),
            );
        }
        if let Some(ref mem) = snap.memory
            && mem.used_pct >= self.config.alerts.memory_threshold_pct
        {
            self.maybe_notify(
                "mem",
                cooldown,
                "High Memory Pressure",
                &format!("RAM usage reached {:.0}%", mem.used_pct),
            );
        }
        if let Some(ref disks) = snap.disks
            && let Some(pct) = disks.primary_used_pct
            && pct >= self.config.alerts.disk_threshold_pct
        {
            self.maybe_notify(
                "disk",
                cooldown,
                "Low Disk Space",
                &format!("{} is {:.0}% full", disks.primary_mount, pct),
            );
        }
    }

    fn maybe_notify(&mut self, key: &'static str, cooldown: Duration, title: &str, body: &str) {
        let should = self
            .alert_cooldowns
            .get(key)
            .is_none_or(|prev| prev.elapsed() >= cooldown);
        if should {
            self.alert_cooldowns.insert(key, Instant::now());
            let _ = self.tools.send_notification(title, body);
        }
    }

    pub fn toggle_keep_awake(&mut self, minutes: u32) -> KeepAwakeStatus {
        if !self.config.is_enabled(KairoFeature::KeepAwake) {
            return KeepAwakeStatus::default();
        }
        if self.keep_awake_cookie.is_some() {
            self.stop_keep_awake();
        } else {
            let reason = if minutes > 0 {
                format!("Kairo Keep Awake ({minutes} min)")
            } else {
                "Kairo Keep Awake".to_string()
            };
            match self.tools.set_keep_awake(true, &reason) {
                Ok(Some(cookie)) => {
                    self.keep_awake_cookie = Some(cookie);
                    if minutes > 0 {
                        self.keep_awake_until =
                            Some(Instant::now() + Duration::from_secs(minutes as u64 * 60));
                        self.keep_awake_mode_label = format!("{minutes}m");
                    } else {
                        self.keep_awake_until = None;
                        self.keep_awake_mode_label = "∞".to_string();
                    }
                }
                Ok(None) => {}
                Err(e) => warn!("Failed to enable keep awake: {e}"),
            }
        }
        self.tick_sample().keep_awake
    }

    pub fn stop_keep_awake(&mut self) {
        if let Some(cookie) = self.keep_awake_cookie.take() {
            let _ = self.tools.release_keep_awake(cookie);
        }
        self.keep_awake_until = None;
        self.keep_awake_mode_label = "Off".to_string();
    }

    pub fn set_feature_enabled(&mut self, id: &str, enabled: bool) -> Result<()> {
        if let Some(feat) = KairoFeature::from_id(id) {
            self.config.set_enabled(feat, enabled);
            if !enabled && feat == KairoFeature::KeepAwake {
                self.stop_keep_awake();
            }
            self.config.save_atomic(&self.config_path)?;
        }
        Ok(())
    }

    pub fn apply_preset(&mut self, preset_id: &str) -> Result<()> {
        let preset = match preset_id {
            "minimal" => FeaturePreset::Minimal,
            "developer" => FeaturePreset::Developer,
            "full" => FeaturePreset::FullSuite,
            _ => FeaturePreset::EssentialsTopBar,
        };
        self.config.enabled_features = preset_feature_map(preset);
        if !self.config.is_enabled(KairoFeature::KeepAwake) {
            self.stop_keep_awake();
        }
        self.config.save_atomic(&self.config_path)?;
        Ok(())
    }

    pub fn push_clipboard_text(&mut self, raw: &str, source_app: &str) -> Result<bool> {
        if !self.config.is_enabled(KairoFeature::ClipboardHistory)
            || self.config.clipboard.private_mode
        {
            return Ok(false);
        }
        let trimmed = raw.trim_end_matches('\0');
        if trimmed.is_empty() {
            return Ok(false);
        }
        if self
            .last_set_clipboard
            .as_deref()
            .is_some_and(|prev| prev == trimmed)
        {
            return Ok(false);
        }

        let src_lower = source_app.to_lowercase();
        if !src_lower.is_empty()
            && self
                .config
                .clipboard
                .excluded_apps
                .iter()
                .any(|ex| src_lower.contains(&ex.to_lowercase()))
        {
            return Ok(false);
        }

        let auto_clean = self.config.is_enabled(KairoFeature::UrlCleaner)
            && self.config.clipboard.auto_clean_urls;
        let (_entry, cleaned_url) = self.clipboard.insert_text(
            trimmed,
            if source_app.is_empty() {
                None
            } else {
                Some(source_app)
            },
            auto_clean,
            self.config.clipboard.max_history,
        )?;

        if let Some(cleaned) = cleaned_url {
            self.last_set_clipboard = Some(cleaned.clone());
            write_system_clipboard(&cleaned);
        } else {
            self.last_set_clipboard = Some(trimmed.to_string());
        }

        self.snapshot.clipboard_count = self.clipboard.count().unwrap_or(0);
        Ok(true)
    }

    pub fn select_clipboard_item(&mut self, id: i64, plain: bool) -> Result<bool> {
        let Some(entry) = self.clipboard.get_by_id(id)? else {
            return Ok(false);
        };
        self.clipboard.touch_used(id)?;
        if let Some(text) = entry.text_content {
            let final_text = if plain {
                text.split_whitespace().collect::<Vec<_>>().join(" ")
            } else {
                text
            };
            self.last_set_clipboard = Some(final_text.clone());
            write_system_clipboard(&final_text);
            return Ok(true);
        }
        if let Some(blob) = entry.blob_path {
            write_system_clipboard_png(&blob);
            return Ok(true);
        }
        Ok(false)
    }

    pub fn copy_snippet(&mut self, id: &str) -> Result<String> {
        let clip_latest = self
            .clipboard
            .query("", false, 1)
            .ok()
            .and_then(|v| v.into_iter().next())
            .and_then(|e| e.text_content);
        let Some(snippet) = self.snippets.list().iter().find(|s| s.id == id).cloned() else {
            return Ok(String::new());
        };
        let expanded = expand_snippet(&snippet.body, clip_latest.as_deref());
        self.last_set_clipboard = Some(expanded.clone());
        write_system_clipboard(&expanded);
        Ok(expanded)
    }

    pub fn upsert_snippet(&mut self, snippet: Snippet) -> Result<()> {
        self.snippets.upsert(snippet)
    }

    pub fn delete_snippet(&mut self, id: &str) -> Result<bool> {
        self.snippets.remove(id)
    }

    pub fn list_scratchpad(&self) -> Result<Vec<ScratchpadNote>> {
        self.scratchpad.list()
    }

    pub fn save_scratchpad(&self, note: &ScratchpadNote) -> Result<()> {
        self.scratchpad.save(note)
    }

    pub fn delete_scratchpad(&self, id: &str) -> Result<()> {
        self.scratchpad.delete(id)
    }

    pub fn query_audio(&self) -> Result<AudioState> {
        self.audio.query_state()
    }

    pub fn query_displays(&self, include_ddc: bool) -> Result<Vec<DisplayMonitor>> {
        let allow_ddc = include_ddc && self.config.is_enabled(KairoFeature::ExternalDdcBrightness);
        self.display.list_monitors(allow_ddc)
    }

    pub fn query_processes(&self, limit: usize) -> Result<Vec<ProcessInfo>> {
        self.processes.top_processes(limit)
    }

    pub fn query_ports(&self) -> Result<Vec<ListeningPort>> {
        self.processes.listening_ports()
    }

    pub fn query_quick_toggles(&self) -> Result<QuickToggleState> {
        self.tools.quick_toggle_state()
    }

    pub fn pick_color(&mut self) -> Result<ColorPickResult> {
        let res = self.tools.pick_color()?;
        self.last_set_clipboard = Some(res.hex.clone());
        write_system_clipboard(&res.hex);
        Ok(res)
    }

    pub fn take_screenshot(&self) -> Result<Option<String>> {
        self.tools.take_screenshot()
    }

    pub fn scan_cleaner(&self) -> Result<Vec<CleanerTarget>> {
        self.tools.scan_cleaner_targets()
    }

    pub fn clean_target(&self, id: &str) -> Result<u64> {
        self.tools.clean_target(id)
    }

    pub fn capabilities(&self) -> Vec<CapabilityReport> {
        self.tools.inspect_capabilities(&self.config)
    }
}

pub fn build_top_bar_summary(cfg: &KairoConfig, snap: &TelemetrySnapshot) -> String {
    let mut parts = Vec::new();
    for w in &cfg.top_bar.widgets {
        match w {
            TopBarWidget::Cpu => {
                if let Some(ref c) = snap.cpu {
                    parts.push(format!("CPU {:.0}%", c.total_pct));
                }
            }
            TopBarWidget::Memory => {
                if let Some(ref m) = snap.memory {
                    parts.push(format!("RAM {:.0}%", m.used_pct));
                }
            }
            TopBarWidget::Temperature => {
                if let Some(ref t) = snap.thermals
                    && let Some(c) = t.primary_celsius
                {
                    parts.push(format_temp(c, cfg.monitor.temp_unit));
                }
            }
            TopBarWidget::NetworkDown => {
                if let Some(ref n) = snap.network {
                    parts.push(format!(
                        "↓{}",
                        format_rate(n.rx_bytes_per_sec, cfg.monitor.network_unit)
                    ));
                }
            }
            TopBarWidget::NetworkUp => {
                if let Some(ref n) = snap.network {
                    parts.push(format!(
                        "↑{}",
                        format_rate(n.tx_bytes_per_sec, cfg.monitor.network_unit)
                    ));
                }
            }
            TopBarWidget::Disk => {
                if let Some(ref d) = snap.disks
                    && let Some(pct) = d.primary_used_pct
                {
                    parts.push(format!("Disk {:.0}%", pct));
                }
            }
            TopBarWidget::Battery => {
                if let Some(ref p) = snap.power
                    && let Some(bat) = p.batteries.first()
                {
                    parts.push(format!("Bat {:.0}%", bat.capacity_pct));
                }
            }
            TopBarWidget::KeepAwake => {
                if snap.keep_awake.active {
                    parts.push(format!("Awake({})", snap.keep_awake.mode_label));
                }
            }
            TopBarWidget::MicMute => {
                if snap.mic_muted == Some(true) {
                    parts.push("MicOff".to_string());
                }
            }
            TopBarWidget::Clipboard => {}
            TopBarWidget::AiUsage => {
                if let Some(ref ai) = snap.ai_usage {
                    parts.push(format!("AI {}", format_usd(ai.today_cost_usd)));
                }
            }
            TopBarWidget::AiLimits => {
                if let Some(ref ai) = snap.ai_usage
                    && let Some(l) = format_plan_limits(ai.five_hour_pct, ai.seven_day_pct)
                {
                    parts.push(l);
                }
            }
        }
    }
    if parts.is_empty() {
        "Kairo".to_string()
    } else {
        parts.join(" · ")
    }
}

/// Wait on a detached child in the background so it never lingers as a zombie
/// (`<defunct>`) under the long-running daemon.
pub fn reap_in_background(mut child: std::process::Child) {
    let _ = std::thread::Builder::new()
        .name("kairo-reaper".into())
        .stack_size(64 * 1024)
        .spawn(move || {
            let _ = child.wait();
        });
}

fn pipe_to_command(bin: &str, args: &[&str], text: &str) -> bool {
    use std::io::Write;
    let Ok(mut child) = Command::new(bin)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(text.as_bytes());
        // stdin drops here so the tool sees EOF.
    }
    reap_in_background(child);
    true
}

pub fn write_system_clipboard(text: &str) {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() && pipe_to_command("wl-copy", &[], text) {
        return;
    }
    pipe_to_command("xclip", &["-selection", "clipboard"], text);
}

fn write_system_clipboard_png(path: &str) {
    if std::env::var_os("WAYLAND_DISPLAY").is_some()
        && let Ok(file) = std::fs::File::open(path)
        && let Ok(child) = Command::new("wl-copy")
            .args(["--type", "image/png"])
            .stdin(file)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
    {
        reap_in_background(child);
    }
}
