// SPDX-License-Identifier: GPL-3.0-or-later

use crate::features::{KairoFeature, default_feature_map};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TopBarMode {
    Auto,
    GnomeExtension,
    TrayOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TopBarWidget {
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
}

impl TopBarWidget {
    pub const fn all() -> &'static [TopBarWidget] {
        &[
            TopBarWidget::Cpu,
            TopBarWidget::Memory,
            TopBarWidget::Temperature,
            TopBarWidget::NetworkDown,
            TopBarWidget::NetworkUp,
            TopBarWidget::Disk,
            TopBarWidget::Battery,
            TopBarWidget::KeepAwake,
            TopBarWidget::MicMute,
            TopBarWidget::Clipboard,
            TopBarWidget::AiUsage,
            TopBarWidget::AiLimits,
        ]
    }

    pub const fn id(&self) -> &'static str {
        match self {
            TopBarWidget::Cpu => "cpu",
            TopBarWidget::Memory => "memory",
            TopBarWidget::Temperature => "temperature",
            TopBarWidget::NetworkDown => "network-down",
            TopBarWidget::NetworkUp => "network-up",
            TopBarWidget::Disk => "disk",
            TopBarWidget::Battery => "battery",
            TopBarWidget::KeepAwake => "keep-awake",
            TopBarWidget::MicMute => "mic-mute",
            TopBarWidget::Clipboard => "clipboard",
            TopBarWidget::AiUsage => "ai-usage",
            TopBarWidget::AiLimits => "ai-limits",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::all().iter().copied().find(|w| w.id() == id)
    }

    pub const fn required_feature(&self) -> KairoFeature {
        match self {
            TopBarWidget::Cpu => KairoFeature::MonitorCpu,
            TopBarWidget::Memory => KairoFeature::MonitorMemory,
            TopBarWidget::Temperature => KairoFeature::MonitorTemperature,
            TopBarWidget::NetworkDown | TopBarWidget::NetworkUp => KairoFeature::MonitorNetwork,
            TopBarWidget::Disk => KairoFeature::MonitorDisk,
            TopBarWidget::Battery => KairoFeature::MonitorPower,
            TopBarWidget::KeepAwake => KairoFeature::KeepAwake,
            TopBarWidget::MicMute => KairoFeature::MicMute,
            TopBarWidget::Clipboard => KairoFeature::ClipboardHistory,
            TopBarWidget::AiUsage | TopBarWidget::AiLimits => KairoFeature::AiUsage,
        }
    }

    pub const fn label(&self) -> &'static str {
        match self {
            TopBarWidget::Cpu => "CPU %",
            TopBarWidget::Memory => "RAM %",
            TopBarWidget::Temperature => "Temperature",
            TopBarWidget::NetworkDown => "Download Speed",
            TopBarWidget::NetworkUp => "Upload Speed",
            TopBarWidget::Disk => "Disk Usage %",
            TopBarWidget::Battery => "Battery %",
            TopBarWidget::KeepAwake => "Keep Awake Indicator",
            TopBarWidget::MicMute => "Mic Mute Indicator",
            TopBarWidget::Clipboard => "Clipboard Icon",
            TopBarWidget::AiUsage => "AI Usage Cost",
            TopBarWidget::AiLimits => "AI Plan Limits",
        }
    }

    pub const fn description(&self) -> &'static str {
        match self {
            TopBarWidget::Cpu => "Processor icon and live aggregate CPU utilization %",
            TopBarWidget::Memory => "Memory chip icon and live available-aware RAM %",
            TopBarWidget::Temperature => "Thermometer icon and primary hardware temperature",
            TopBarWidget::NetworkDown => "Cloud-down icon and live network download rate",
            TopBarWidget::NetworkUp => "Cloud-up icon and live network upload rate",
            TopBarWidget::Disk => "Drive icon and primary mount capacity %",
            TopBarWidget::Battery => "Battery icon and current charge level %",
            TopBarWidget::KeepAwake => "Coffee cup icon showing active Keep Awake timer",
            TopBarWidget::MicMute => "Microphone icon showing live mute state",
            TopBarWidget::Clipboard => "Clipboard icon with recent copy quick menu",
            TopBarWidget::AiUsage => "Sparkle icon and today's estimated Claude Code cost",
            TopBarWidget::AiLimits => "Gauge icon and Claude plan 5-hour and weekly limit used",
        }
    }

    pub const fn icon_name(&self) -> &'static str {
        match self {
            TopBarWidget::Cpu => "kairo-cpu-symbolic",
            TopBarWidget::Memory => "kairo-ram-symbolic",
            TopBarWidget::Temperature => "kairo-temp-symbolic",
            TopBarWidget::NetworkDown => "kairo-down-symbolic",
            TopBarWidget::NetworkUp => "kairo-up-symbolic",
            TopBarWidget::Disk => "kairo-disk-symbolic",
            TopBarWidget::Battery => "kairo-battery-symbolic",
            TopBarWidget::KeepAwake => "kairo-awake-symbolic",
            TopBarWidget::MicMute => "kairo-mic-symbolic",
            TopBarWidget::Clipboard => "kairo-clipboard-symbolic",
            TopBarWidget::AiUsage => "kairo-ai-symbolic",
            TopBarWidget::AiLimits => "kairo-ai-limit-symbolic",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TempUnit {
    #[default]
    Celsius,
    Fahrenheit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NetUnit {
    #[default]
    BytesPerSec,
    BitsPerSec,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TopBarConfig {
    pub mode: TopBarMode,
    pub widgets: Vec<TopBarWidget>,
    pub refresh_interval_ms: u64,
    pub show_icons: bool,
    pub fixed_width: bool,
    pub hide_zeros: bool,
}

impl Default for TopBarConfig {
    fn default() -> Self {
        Self {
            mode: TopBarMode::Auto,
            widgets: vec![
                TopBarWidget::Cpu,
                TopBarWidget::Memory,
                TopBarWidget::Temperature,
                TopBarWidget::NetworkDown,
                TopBarWidget::NetworkUp,
                TopBarWidget::Disk,
                TopBarWidget::KeepAwake,
                TopBarWidget::MicMute,
                TopBarWidget::Clipboard,
            ],
            refresh_interval_ms: 2000,
            show_icons: true,
            fixed_width: true,
            hide_zeros: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MonitorConfig {
    pub temp_unit: TempUnit,
    pub preferred_temp_sensor: Option<String>,
    pub disk_mount: String,
    pub network_filter_virtual: bool,
    pub network_unit: NetUnit,
    pub include_public_ip: bool,
    pub history_len: usize,
}

impl Default for MonitorConfig {
    fn default() -> Self {
        Self {
            temp_unit: TempUnit::Celsius,
            preferred_temp_sensor: None,
            disk_mount: "/".to_string(),
            network_filter_virtual: true,
            network_unit: NetUnit::BytesPerSec,
            include_public_ip: false,
            history_len: 60,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardConfig {
    pub max_history: usize,
    pub max_image_bytes: usize,
    pub auto_clean_urls: bool,
    pub private_mode: bool,
    pub auto_clear_minutes: Option<u64>,
    pub clear_on_exit: bool,
    pub strip_formatting_default: bool,
    pub excluded_apps: Vec<String>,
}

impl Default for ClipboardConfig {
    fn default() -> Self {
        Self {
            max_history: 150,
            max_image_bytes: 4 * 1024 * 1024,
            auto_clean_urls: true,
            private_mode: false,
            auto_clear_minutes: None,
            clear_on_exit: false,
            strip_formatting_default: false,
            excluded_apps: vec![
                "keepassxc".to_string(),
                "bitwarden".to_string(),
                "1password".to_string(),
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AlertConfig {
    pub enabled: bool,
    pub cpu_threshold_pct: f32,
    pub temp_threshold_c: f32,
    pub memory_threshold_pct: f32,
    pub disk_threshold_pct: f32,
    pub battery_low_pct: f32,
    pub cooldown_seconds: u64,
}

impl Default for AlertConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            cpu_threshold_pct: 92.0,
            temp_threshold_c: 88.0,
            memory_threshold_pct: 90.0,
            disk_threshold_pct: 92.0,
            battery_low_pct: 15.0,
            cooldown_seconds: 180,
        }
    }
}

/// AI Usage settings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AiUsageConfig {
    /// How often the daemon re-reads Claude Code's logs and the plan limits file.
    pub refresh_interval_ms: u64,
}

impl AiUsageConfig {
    pub const MIN_REFRESH_MS: u64 = 250;
    pub const MAX_REFRESH_MS: u64 = 60 * 60 * 1000;
    pub const DEFAULT_REFRESH_MS: u64 = 20_000;

    /// The interval clamped to what the daemon accepts.
    pub fn refresh_interval(&self) -> std::time::Duration {
        std::time::Duration::from_millis(
            self.refresh_interval_ms
                .clamp(Self::MIN_REFRESH_MS, Self::MAX_REFRESH_MS),
        )
    }
}

impl Default for AiUsageConfig {
    fn default() -> Self {
        Self {
            refresh_interval_ms: Self::DEFAULT_REFRESH_MS,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct KairoConfig {
    pub schema_version: u32,
    pub enabled_features: BTreeMap<KairoFeature, bool>,
    pub top_bar: TopBarConfig,
    pub monitor: MonitorConfig,
    pub clipboard: ClipboardConfig,
    pub alerts: AlertConfig,
    pub ai_usage: AiUsageConfig,
}

impl Default for KairoConfig {
    fn default() -> Self {
        Self {
            schema_version: 1,
            enabled_features: default_feature_map(),
            top_bar: TopBarConfig::default(),
            monitor: MonitorConfig::default(),
            clipboard: ClipboardConfig::default(),
            alerts: AlertConfig::default(),
            ai_usage: AiUsageConfig::default(),
        }
    }
}

impl KairoConfig {
    pub fn default_config_dir() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("kairo")
    }

    pub fn default_data_dir() -> PathBuf {
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("kairo")
    }

    pub fn default_config_path() -> PathBuf {
        Self::default_config_dir().join("config.toml")
    }

    pub fn load_or_default(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(raw) => match toml::from_str::<KairoConfig>(&raw) {
                Ok(mut cfg) => {
                    cfg.normalize();
                    cfg
                }
                Err(_) => Self::default(),
            },
            Err(_) => Self::default(),
        }
    }

    pub fn normalize(&mut self) {
        let defaults = default_feature_map();
        for (feat, def) in defaults {
            self.enabled_features.entry(feat).or_insert(def);
        }
        self.top_bar.refresh_interval_ms = self.top_bar.refresh_interval_ms.clamp(500, 60_000);
        self.monitor.history_len = self.monitor.history_len.clamp(15, 300);
        if self.monitor.disk_mount.trim().is_empty() {
            self.monitor.disk_mount = "/".to_string();
        }
        self.clipboard.max_history = self.clipboard.max_history.clamp(10, 5000);
    }

    pub fn save_atomic(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let encoded = toml::to_string_pretty(self)?;
        let tmp = path.with_extension("toml.tmp");
        {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(encoded.as_bytes())?;
            file.sync_all()?;
        }
        fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn is_enabled(&self, feature: KairoFeature) -> bool {
        self.enabled_features
            .get(&feature)
            .copied()
            .unwrap_or_else(|| feature.descriptor().default_enabled)
    }

    pub fn set_enabled(&mut self, feature: KairoFeature, enabled: bool) {
        self.enabled_features.insert(feature, enabled);
    }

    pub fn any_monitor_enabled(&self) -> bool {
        [
            KairoFeature::MonitorCpu,
            KairoFeature::MonitorMemory,
            KairoFeature::MonitorTemperature,
            KairoFeature::MonitorNetwork,
            KairoFeature::MonitorDisk,
            KairoFeature::MonitorPower,
            KairoFeature::SystemAlerts,
        ]
        .iter()
        .any(|f| self.is_enabled(*f))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trip_preserves_custom_choices() {
        let dir = std::env::temp_dir().join(format!("kairo-cfg-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("config.toml");
        let mut cfg = KairoConfig::default();
        cfg.set_enabled(KairoFeature::SystemCleaner, false);
        cfg.monitor.temp_unit = TempUnit::Fahrenheit;
        cfg.top_bar.refresh_interval_ms = 1000;
        cfg.save_atomic(&path).unwrap();

        let loaded = KairoConfig::load_or_default(&path);
        assert!(!loaded.is_enabled(KairoFeature::SystemCleaner));
        assert_eq!(loaded.monitor.temp_unit, TempUnit::Fahrenheit);
        assert_eq!(loaded.top_bar.refresh_interval_ms, 1000);
        for w in TopBarWidget::all() {
            assert_eq!(TopBarWidget::from_id(w.id()), Some(*w));
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
