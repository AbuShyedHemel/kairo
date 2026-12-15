// SPDX-License-Identifier: GPL-3.0-or-later

use crate::config::{NetUnit, TempUnit};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CpuMetrics {
    pub total_pct: f32,
    pub per_core_pct: Vec<f32>,
    pub load_avg_1m: f32,
    pub load_avg_5m: f32,
    pub load_avg_15m: f32,
    pub freq_mhz: Option<u32>,
    pub core_count: usize,
    pub history: Vec<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MemoryMetrics {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub cached_bytes: u64,
    pub buffers_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
    pub used_pct: f32,
    pub history: Vec<f32>,
}

impl MemoryMetrics {
    pub fn pressure_label(&self) -> &'static str {
        if self.used_pct >= 88.0 {
            "High"
        } else if self.used_pct >= 70.0 {
            "Elevated"
        } else {
            "Normal"
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TempSensor {
    pub id: String,
    pub chip: String,
    pub label: String,
    pub celsius: f32,
    pub high_celsius: Option<f32>,
    pub crit_celsius: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FanReading {
    pub id: String,
    pub label: String,
    pub rpm: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ThermalMetrics {
    pub primary_celsius: Option<f32>,
    pub primary_label: String,
    pub sensors: Vec<TempSensor>,
    pub fans: Vec<FanReading>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetInterfaceStats {
    pub name: String,
    pub is_virtual: bool,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_bytes_per_sec: f64,
    pub tx_bytes_per_sec: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct NetworkMetrics {
    pub rx_bytes_per_sec: f64,
    pub tx_bytes_per_sec: f64,
    pub session_rx_bytes: u64,
    pub session_tx_bytes: u64,
    pub active_interface: Option<String>,
    pub local_ipv4: Option<String>,
    pub public_ip: Option<String>,
    pub interfaces: Vec<NetInterfaceStats>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskVolume {
    pub mount_point: String,
    pub device: String,
    pub fs_type: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub used_pct: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DiskMetrics {
    pub primary_mount: String,
    pub primary_used_pct: Option<f32>,
    pub volumes: Vec<DiskVolume>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatteryInfo {
    pub name: String,
    pub status: String,
    pub capacity_pct: f32,
    pub power_watts: Option<f32>,
    pub cycle_count: Option<u32>,
    pub time_remaining_mins: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PowerMetrics {
    pub ac_online: Option<bool>,
    pub batteries: Vec<BatteryInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct KeepAwakeStatus {
    pub active: bool,
    pub remaining_seconds: Option<u64>,
    pub mode_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TelemetrySnapshot {
    pub timestamp_ms: i64,
    pub cpu: Option<CpuMetrics>,
    pub memory: Option<MemoryMetrics>,
    pub thermals: Option<ThermalMetrics>,
    pub network: Option<NetworkMetrics>,
    pub disks: Option<DiskMetrics>,
    pub power: Option<PowerMetrics>,
    pub keep_awake: KeepAwakeStatus,
    pub mic_muted: Option<bool>,
    #[serde(default)]
    pub audio_volume_pct: Option<u32>,
    #[serde(default)]
    pub audio_muted: Option<bool>,
    #[serde(default)]
    pub brightness_pct: Option<u32>,
    pub clipboard_count: usize,
    pub clipboard_private: bool,
    pub top_bar_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessInfo {
    pub pid: i32,
    pub name: String,
    pub cpu_pct: f32,
    pub memory_bytes: u64,
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListeningPort {
    pub protocol: String,
    pub local_addr: String,
    pub port: u16,
    pub pid: Option<i32>,
    pub process_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioDevice {
    pub id: u32,
    pub name: String,
    pub description: String,
    pub volume: f32,
    pub muted: bool,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioStream {
    pub id: u32,
    pub app_name: String,
    pub media_name: Option<String>,
    pub volume: f32,
    pub muted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AudioState {
    pub sinks: Vec<AudioDevice>,
    pub sources: Vec<AudioDevice>,
    pub streams: Vec<AudioStream>,
    pub mic_muted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplayMonitor {
    pub id: String,
    pub name: String,
    pub is_internal: bool,
    pub brightness_pct: u32,
    pub raw_current: u32,
    pub raw_max: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct QuickToggleState {
    pub dark_mode: bool,
    pub dnd_enabled: bool,
    pub power_profile: Option<String>,
    pub bluetooth_powered: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColorPickResult {
    pub hex: String,
    pub rgb: String,
    pub hsl: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanerTarget {
    pub id: String,
    pub title: String,
    pub path: String,
    pub description: String,
    pub bytes: u64,
    pub item_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapabilityReport {
    pub id: String,
    pub title: String,
    pub description: String,
    pub available: bool,
    pub detail: String,
    pub used_by: Vec<String>,
}

pub fn format_temp(celsius: f32, unit: TempUnit) -> String {
    match unit {
        TempUnit::Celsius => format!("{:.0}°C", celsius),
        TempUnit::Fahrenheit => format!("{:.0}°F", celsius * 9.0 / 5.0 + 32.0),
    }
}

pub fn format_rate(bytes_per_sec: f64, unit: NetUnit) -> String {
    let val = match unit {
        NetUnit::BytesPerSec => bytes_per_sec,
        NetUnit::BitsPerSec => bytes_per_sec * 8.0,
    };
    let suffix = match unit {
        NetUnit::BytesPerSec => "B/s",
        NetUnit::BitsPerSec => "bps",
    };
    let k_suffix = match unit {
        NetUnit::BytesPerSec => "KB/s",
        NetUnit::BitsPerSec => "Kbps",
    };
    let m_suffix = match unit {
        NetUnit::BytesPerSec => "MB/s",
        NetUnit::BitsPerSec => "Mbps",
    };
    let g_suffix = match unit {
        NetUnit::BytesPerSec => "GB/s",
        NetUnit::BitsPerSec => "Gbps",
    };

    if val < 1024.0 {
        format!("{:.0} {}", val.max(0.0), suffix)
    } else if val < 1024.0 * 1024.0 {
        format!("{:.1} {}", val / 1024.0, k_suffix)
    } else if val < 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} {}", val / (1024.0 * 1024.0), m_suffix)
    } else {
        format!("{:.2} {}", val / (1024.0 * 1024.0 * 1024.0), g_suffix)
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else if b < TB {
        format!("{:.1} GB", b / GB)
    } else {
        format!("{:.2} TB", b / TB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_formatting_matches_human_expectations() {
        assert_eq!(format_rate(54.0, NetUnit::BytesPerSec), "54 B/s");
        assert_eq!(format_rate(2048.0, NetUnit::BytesPerSec), "2.0 KB/s");
        assert_eq!(format_rate(1_572_864.0, NetUnit::BytesPerSec), "1.5 MB/s");
        assert_eq!(format_temp(51.4, TempUnit::Celsius), "51°C");
    }
}
