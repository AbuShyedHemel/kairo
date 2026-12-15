// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::Result;
use kairo_core::config::KairoConfig;
use kairo_core::metrics::{
    AudioState, CapabilityReport, CleanerTarget, ColorPickResult, CpuMetrics, DiskMetrics,
    DisplayMonitor, ListeningPort, MemoryMetrics, NetworkMetrics, PowerMetrics, ProcessInfo,
    QuickToggleState, ThermalMetrics,
};

/// OS abstraction boundary. `kairo-platform-linux` implements these traits today;
/// a future `kairo-platform-windows` crate can plug into the same surface.
pub trait TelemetryBackend: Send {
    fn sample_cpu(&mut self, history_len: usize) -> Result<CpuMetrics>;
    fn sample_memory(&mut self, history_len: usize) -> Result<MemoryMetrics>;
    fn sample_thermals(&mut self, preferred_sensor: Option<&str>) -> Result<ThermalMetrics>;
    fn sample_network(
        &mut self,
        filter_virtual: bool,
        include_public_ip: bool,
    ) -> Result<NetworkMetrics>;
    fn sample_disks(&mut self, primary_mount: &str) -> Result<DiskMetrics>;
    fn sample_power(&mut self) -> Result<PowerMetrics>;
}

pub trait ProcessBackend: Send + Sync {
    fn top_processes(&self, limit: usize) -> Result<Vec<ProcessInfo>>;
    fn kill_process(&self, pid: i32, force: bool) -> Result<()>;
    fn listening_ports(&self) -> Result<Vec<ListeningPort>>;
}

pub trait AudioBackend: Send + Sync {
    fn query_state(&self) -> Result<AudioState>;
    fn set_node_volume(&self, node_id: u32, volume: f32) -> Result<()>;
    fn set_node_mute(&self, node_id: u32, muted: bool) -> Result<()>;
    fn set_default_sink(&self, node_id: u32) -> Result<()>;
    fn set_default_source(&self, node_id: u32) -> Result<()>;
    fn toggle_mic_mute(&self) -> Result<bool>;
}

pub trait DisplayBackend: Send + Sync {
    fn list_monitors(&self, include_ddc: bool) -> Result<Vec<DisplayMonitor>>;
    fn set_brightness(&self, monitor_id: &str, pct: u32) -> Result<()>;
}

pub trait PowerAndToolsBackend: Send + Sync {
    fn set_keep_awake(&self, active: bool, reason: &str) -> Result<Option<u32>>;
    fn release_keep_awake(&self, cookie: u32) -> Result<()>;
    fn quick_toggle_state(&self) -> Result<QuickToggleState>;
    fn run_quick_toggle(&self, action: &str) -> Result<()>;
    fn pick_color(&self) -> Result<ColorPickResult>;
    fn take_screenshot(&self) -> Result<Option<String>>;
    fn send_notification(&self, title: &str, body: &str) -> Result<()>;
    fn scan_cleaner_targets(&self) -> Result<Vec<CleanerTarget>>;
    fn clean_target(&self, target_id: &str) -> Result<u64>;
    fn inspect_capabilities(&self, config: &KairoConfig) -> Vec<CapabilityReport>;
}
