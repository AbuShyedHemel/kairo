// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::Result;
use kairo_core::metrics::{
    BatteryInfo, CpuMetrics, DiskMetrics, DiskVolume, FanReading, MemoryMetrics, NetInterfaceStats,
    NetworkMetrics, PowerMetrics, TempSensor, ThermalMetrics,
};
use kairo_platform::TelemetryBackend;
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::ffi::{CStr, CString};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Disk capacity changes slowly; `statvfs` on removable/FUSE/NTFS mounts can be slow.
const DISK_SAMPLE_INTERVAL: Duration = Duration::from_secs(10);
/// Battery sysfs reads go through ACPI on many laptops and are comparatively expensive.
const POWER_SAMPLE_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, Default)]
struct CpuTicks {
    total: u64,
    idle: u64,
}

#[derive(Debug, Clone, Copy, Default)]
struct NetPrev {
    rx_bytes: u64,
    tx_bytes: u64,
}

#[derive(Debug, Clone)]
struct HwmonTempPath {
    id: String,
    chip: String,
    label: String,
    input_path: PathBuf,
    max_celsius: Option<f32>,
    crit_celsius: Option<f32>,
}

#[derive(Debug, Clone)]
struct HwmonFanPath {
    id: String,
    label: String,
    input_path: PathBuf,
}

pub struct LinuxTelemetry {
    scratch: String,
    prev_cpu: Vec<CpuTicks>,
    cpu_history: VecDeque<f32>,
    mem_history: VecDeque<f32>,
    prev_net: BTreeMap<String, NetPrev>,
    prev_net_time: Option<Instant>,
    session_rx: u64,
    session_tx: u64,
    temp_paths: Vec<HwmonTempPath>,
    fan_paths: Vec<HwmonFanPath>,
    freq_paths: Vec<PathBuf>,
    sensors_discovered: bool,
    disk_cache: Option<(Instant, DiskMetrics)>,
    power_cache: Option<(Instant, PowerMetrics)>,
}

impl Default for LinuxTelemetry {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxTelemetry {
    pub fn new() -> Self {
        Self {
            scratch: String::with_capacity(8192),
            prev_cpu: Vec::new(),
            cpu_history: VecDeque::with_capacity(64),
            mem_history: VecDeque::with_capacity(64),
            prev_net: BTreeMap::new(),
            prev_net_time: None,
            session_rx: 0,
            session_tx: 0,
            temp_paths: Vec::new(),
            fan_paths: Vec::new(),
            freq_paths: discover_cpufreq_paths(),
            sensors_discovered: false,
            disk_cache: None,
            power_cache: None,
        }
    }

    /// Reads `path` into the reusable scratch buffer and hands it to `f` without
    /// allocating a fresh `String` per sample.
    fn with_file<T>(&mut self, path: &str, f: impl FnOnce(&str) -> T) -> Result<T> {
        let mut buf = std::mem::take(&mut self.scratch);
        buf.clear();
        let res = File::open(path).and_then(|mut file| file.read_to_string(&mut buf));
        let out = res.map(|_| f(&buf));
        self.scratch = buf;
        Ok(out?)
    }

    /// Average current frequency across all online cores (cpu0 alone is often parked
    /// at its minimum clock and badly under-reports the real package frequency).
    fn average_freq_mhz(&self) -> Option<u32> {
        let mut sum = 0u64;
        let mut n = 0u64;
        for p in &self.freq_paths {
            if let Some(khz) = read_trimmed(p).and_then(|s| s.parse::<u64>().ok()) {
                sum += khz;
                n += 1;
            }
        }
        if let Some(avg_khz) = sum.checked_div(n) {
            return Some((avg_khz / 1000) as u32);
        }
        // Fallback for VMs / kernels without cpufreq: average "cpu MHz" in /proc/cpuinfo.
        let raw = fs::read_to_string("/proc/cpuinfo").ok()?;
        let (mut total, mut count) = (0.0f64, 0u32);
        for line in raw.lines() {
            if let Some(v) = line.strip_prefix("cpu MHz")
                && let Some((_, num)) = v.split_once(':')
                && let Ok(mhz) = num.trim().parse::<f64>()
            {
                total += mhz;
                count += 1;
            }
        }
        (count > 0).then(|| (total / count as f64).round() as u32)
    }

    fn ensure_sensors_discovered(&mut self) {
        if self.sensors_discovered {
            return;
        }
        self.sensors_discovered = true;
        self.discover_hwmon_sensors();
    }

    fn discover_hwmon_sensors(&mut self) {
        self.temp_paths.clear();
        self.fan_paths.clear();

        if let Ok(entries) = fs::read_dir("/sys/class/hwmon") {
            let mut dirs: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
            dirs.sort();
            for hwmon_dir in dirs {
                let chip = read_trimmed(&hwmon_dir.join("name")).unwrap_or_else(|| {
                    hwmon_dir
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                });

                if let Ok(files) = fs::read_dir(&hwmon_dir) {
                    let mut names: Vec<String> = files
                        .filter_map(Result::ok)
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .collect();
                    names.sort();

                    for fname in names {
                        if fname.starts_with("temp") && fname.ends_with("_input") {
                            let prefix = fname.trim_end_matches("_input");
                            let input_path = hwmon_dir.join(&fname);
                            let label = read_trimmed(&hwmon_dir.join(format!("{prefix}_label")))
                                .unwrap_or_else(|| format!("{chip} {prefix}"));
                            let max_celsius =
                                read_trimmed(&hwmon_dir.join(format!("{prefix}_max")))
                                    .and_then(|s| s.parse::<f32>().ok())
                                    .map(|mv| mv / 1000.0);
                            let crit_celsius =
                                read_trimmed(&hwmon_dir.join(format!("{prefix}_crit")))
                                    .and_then(|s| s.parse::<f32>().ok())
                                    .map(|mv| mv / 1000.0);
                            let hw_name = hwmon_dir
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned();
                            self.temp_paths.push(HwmonTempPath {
                                id: format!("{hw_name}:{prefix}"),
                                chip: chip.clone(),
                                label,
                                input_path,
                                max_celsius,
                                crit_celsius,
                            });
                        } else if fname.starts_with("fan") && fname.ends_with("_input") {
                            let prefix = fname.trim_end_matches("_input");
                            let label = read_trimmed(&hwmon_dir.join(format!("{prefix}_label")))
                                .unwrap_or_else(|| format!("{chip} {prefix}"));
                            let hw_name = hwmon_dir
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned();
                            self.fan_paths.push(HwmonFanPath {
                                id: format!("{hw_name}:{prefix}"),
                                label,
                                input_path: hwmon_dir.join(&fname),
                            });
                        }
                    }
                }
            }
        }

        // Fallback thermal_zone* if no hwmon temp sensors exist
        if self.temp_paths.is_empty()
            && let Ok(entries) = fs::read_dir("/sys/class/thermal")
        {
            let mut dirs: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("thermal_zone"))
                })
                .collect();
            dirs.sort();
            for zdir in dirs {
                let input_path = zdir.join("temp");
                if input_path.exists() {
                    let zname = zdir
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    let label = read_trimmed(&zdir.join("type")).unwrap_or_else(|| zname.clone());
                    self.temp_paths.push(HwmonTempPath {
                        id: zname,
                        chip: "thermal_zone".to_string(),
                        label,
                        input_path,
                        max_celsius: None,
                        crit_celsius: None,
                    });
                }
            }
        }
    }
}

impl TelemetryBackend for LinuxTelemetry {
    fn sample_cpu(&mut self, history_len: usize) -> Result<CpuMetrics> {
        let parsed = self.with_file("/proc/stat", parse_proc_stat)?;

        let mut total_pct = 0.0f32;
        let mut per_core_pct = Vec::with_capacity(parsed.len().saturating_sub(1));

        for (idx, cur) in parsed.iter().enumerate() {
            let pct = if let Some(prev) = self.prev_cpu.get(idx) {
                let total_delta = cur.total.saturating_sub(prev.total);
                let idle_delta = cur.idle.saturating_sub(prev.idle);
                if total_delta > 0 {
                    ((total_delta.saturating_sub(idle_delta)) as f64 / total_delta as f64 * 100.0)
                        as f32
                } else {
                    0.0
                }
            } else {
                0.0
            };

            if idx == 0 {
                total_pct = pct.clamp(0.0, 100.0);
            } else {
                per_core_pct.push(pct.clamp(0.0, 100.0));
            }
        }
        self.prev_cpu = parsed;

        push_history(&mut self.cpu_history, total_pct, history_len);

        let (load_avg_1m, load_avg_5m, load_avg_15m) = self
            .with_file("/proc/loadavg", parse_loadavg)
            .unwrap_or((0.0, 0.0, 0.0));

        let freq_mhz = self.average_freq_mhz();

        Ok(CpuMetrics {
            total_pct,
            core_count: per_core_pct.len().max(1),
            per_core_pct,
            load_avg_1m,
            load_avg_5m,
            load_avg_15m,
            freq_mhz,
            history: self.cpu_history.iter().copied().collect(),
        })
    }

    fn sample_memory(&mut self, history_len: usize) -> Result<MemoryMetrics> {
        let mut metrics = self.with_file("/proc/meminfo", parse_proc_meminfo)?;
        push_history(&mut self.mem_history, metrics.used_pct, history_len);
        metrics.history = self.mem_history.iter().copied().collect();
        Ok(metrics)
    }

    fn sample_thermals(&mut self, preferred_sensor: Option<&str>) -> Result<ThermalMetrics> {
        self.ensure_sensors_discovered();
        let mut sensors = Vec::with_capacity(self.temp_paths.len());
        for s in &self.temp_paths {
            if let Some(raw) = read_trimmed(&s.input_path)
                && let Ok(milli) = raw.parse::<i64>()
            {
                let celsius = milli as f32 / 1000.0;
                if (-40.0..=150.0).contains(&celsius) {
                    sensors.push(TempSensor {
                        id: s.id.clone(),
                        chip: s.chip.clone(),
                        label: s.label.clone(),
                        celsius,
                        high_celsius: s.max_celsius,
                        crit_celsius: s.crit_celsius,
                    });
                }
            }
        }

        let mut fans = Vec::with_capacity(self.fan_paths.len());
        for f in &self.fan_paths {
            if let Some(raw) = read_trimmed(&f.input_path)
                && let Ok(rpm) = raw.parse::<u32>()
            {
                fans.push(FanReading {
                    id: f.id.clone(),
                    label: f.label.clone(),
                    rpm,
                });
            }
        }

        let primary = select_primary_sensor(&sensors, preferred_sensor);
        let (primary_celsius, primary_label) = match primary {
            Some(s) => (Some(s.celsius), s.label.clone()),
            None => (None, "Unavailable".to_string()),
        };

        Ok(ThermalMetrics {
            primary_celsius,
            primary_label,
            sensors,
            fans,
        })
    }

    fn sample_network(
        &mut self,
        filter_virtual: bool,
        _include_public_ip: bool,
    ) -> Result<NetworkMetrics> {
        let parsed = self.with_file("/proc/net/dev", parse_proc_net_dev)?;
        let now = Instant::now();
        let elapsed = self
            .prev_net_time
            .map(|t| now.duration_since(t).as_secs_f64())
            .unwrap_or(0.0);

        let mut total_rx_rate = 0.0;
        let mut total_tx_rate = 0.0;
        let mut interfaces = Vec::with_capacity(parsed.len());
        let mut best_iface: Option<(String, f64)> = None;

        for (name, cur) in &parsed {
            let is_virtual = is_virtual_interface(name);
            let (rx_rate, tx_rate) = if elapsed > 0.05
                && let Some(prev) = self.prev_net.get(name)
            {
                let drx = cur.rx_bytes.saturating_sub(prev.rx_bytes);
                let dtx = cur.tx_bytes.saturating_sub(prev.tx_bytes);
                let include_in_total = !filter_virtual || !is_virtual;
                if include_in_total {
                    self.session_rx = self.session_rx.saturating_add(drx);
                    self.session_tx = self.session_tx.saturating_add(dtx);
                }
                (drx as f64 / elapsed, dtx as f64 / elapsed)
            } else {
                (0.0, 0.0)
            };

            let include_in_total = !filter_virtual || !is_virtual;
            if include_in_total {
                total_rx_rate += rx_rate;
                total_tx_rate += tx_rate;
                let combined = rx_rate + tx_rate;
                if best_iface
                    .as_ref()
                    .is_none_or(|(_, best_rate)| combined > *best_rate)
                {
                    best_iface = Some((name.clone(), combined));
                }
            }

            if !filter_virtual || !is_virtual {
                interfaces.push(NetInterfaceStats {
                    name: name.clone(),
                    is_virtual,
                    rx_bytes: cur.rx_bytes,
                    tx_bytes: cur.tx_bytes,
                    rx_bytes_per_sec: rx_rate,
                    tx_bytes_per_sec: tx_rate,
                });
            }
        }

        self.prev_net = parsed;
        self.prev_net_time = Some(now);

        let preferred_name = best_iface.as_ref().map(|(n, _)| n.as_str());
        let local_ipv4 = detect_local_ipv4(preferred_name);

        Ok(NetworkMetrics {
            rx_bytes_per_sec: total_rx_rate,
            tx_bytes_per_sec: total_tx_rate,
            session_rx_bytes: self.session_rx,
            session_tx_bytes: self.session_tx,
            active_interface: best_iface.map(|(n, _)| n),
            local_ipv4,
            public_ip: None,
            interfaces,
        })
    }

    fn sample_disks(&mut self, primary_mount: &str) -> Result<DiskMetrics> {
        if let Some((at, cached)) = &self.disk_cache
            && at.elapsed() < DISK_SAMPLE_INTERVAL
            && cached.primary_mount == primary_mount
        {
            return Ok(cached.clone());
        }

        let entries = self.with_file("/proc/mounts", |raw| {
            raw.lines()
                .filter_map(|line| {
                    let mut parts = line.split_whitespace();
                    let device = parts.next()?;
                    let mount = parts.next()?;
                    let fs_type = parts.next()?;
                    (!is_pseudo_fs(fs_type, mount)).then(|| {
                        (
                            unescape_mount_field(device),
                            unescape_mount_field(mount),
                            fs_type.to_string(),
                        )
                    })
                })
                .collect::<Vec<_>>()
        })?;

        // One row per backing device: bind mounts and btrfs subvolumes of the same
        // filesystem would otherwise be listed (and counted) several times. The
        // configured primary mount is always kept so the top-bar value stays exact.
        let mut seen_devices = HashSet::new();
        let mut volumes = Vec::new();
        for (device, mount, fs_type) in entries {
            let is_primary = mount == primary_mount;
            let device_key = if device.starts_with('/') {
                device.clone()
            } else {
                format!("{device}:{mount}")
            };
            if !seen_devices.insert(device_key) && !is_primary {
                continue;
            }
            if let Some(vol) = statvfs_volume(&mount, &device, &fs_type)
                && vol.total_bytes > 0
            {
                volumes.push(vol);
            }
        }

        volumes.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
        let primary_used_pct = volumes
            .iter()
            .find(|v| v.mount_point == primary_mount)
            .or_else(|| volumes.first())
            .map(|v| v.used_pct);

        let metrics = DiskMetrics {
            primary_mount: primary_mount.to_string(),
            primary_used_pct,
            volumes,
        };
        self.disk_cache = Some((Instant::now(), metrics.clone()));
        Ok(metrics)
    }

    fn sample_power(&mut self) -> Result<PowerMetrics> {
        if let Some((at, cached)) = &self.power_cache
            && at.elapsed() < POWER_SAMPLE_INTERVAL
        {
            return Ok(cached.clone());
        }
        let mut ac_online = None;
        let mut batteries = Vec::new();

        if let Ok(entries) = fs::read_dir("/sys/class/power_supply") {
            let mut dirs: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
            dirs.sort();
            for dir in dirs {
                let kind = read_trimmed(&dir.join("type")).unwrap_or_default();
                let name = dir
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                if kind.eq_ignore_ascii_case("Mains") {
                    if let Some(on) = read_trimmed(&dir.join("online")) {
                        ac_online = Some(on == "1");
                    }
                } else if kind.eq_ignore_ascii_case("Battery") {
                    if read_trimmed(&dir.join("present")).is_some_and(|p| p == "0")
                        || read_trimmed(&dir.join("scope"))
                            .is_some_and(|s| s.eq_ignore_ascii_case("Device"))
                    {
                        // Absent slot, or a peripheral (mouse/keyboard) battery.
                        continue;
                    }
                    let read_f64 = |name: &str| {
                        read_trimmed(&dir.join(name)).and_then(|s| s.parse::<f64>().ok())
                    };
                    let energy_now = read_f64("energy_now");
                    let energy_full = read_f64("energy_full");
                    let charge_now = read_f64("charge_now");
                    let charge_full = read_f64("charge_full");
                    let current_now = read_f64("current_now").map(f64::abs);
                    // Prefer the kernel's capacity; fall back to energy/charge ratios.
                    // A battery whose level cannot be read at all (broken ACPI, dead
                    // cell) is skipped instead of being reported as a misleading 0%.
                    let Some(capacity_pct) = read_f64("capacity")
                        .or_else(|| match (energy_now, energy_full) {
                            (Some(n), Some(f)) if f > 0.0 => Some(n / f * 100.0),
                            _ => None,
                        })
                        .or_else(|| match (charge_now, charge_full) {
                            (Some(n), Some(f)) if f > 0.0 => Some(n / f * 100.0),
                            _ => None,
                        })
                        .map(|v| v.clamp(0.0, 100.0) as f32)
                    else {
                        continue;
                    };
                    let status =
                        read_trimmed(&dir.join("status")).unwrap_or_else(|| "Unknown".to_string());
                    let power_uw = read_f64("power_now").map(f64::abs).or_else(|| {
                        let volt = read_f64("voltage_now")?;
                        Some(current_now? * volt / 1_000_000.0)
                    });
                    let power_watts = power_uw
                        .filter(|uw| *uw > 0.0)
                        .map(|uw| (uw / 1_000_000.0) as f32);
                    // Time estimate from energy (µWh / µW) or, on charge-reporting
                    // batteries, from charge (µAh / µA).
                    let time_remaining_mins = estimate_battery_minutes(
                        &status,
                        power_uw.zip(energy_now).map(|(p, n)| (p, n, energy_full)),
                        current_now
                            .zip(charge_now)
                            .map(|(c, n)| (c, n, charge_full)),
                    );
                    let cycle_count = read_trimmed(&dir.join("cycle_count"))
                        .and_then(|s| s.parse::<u32>().ok())
                        .filter(|c| *c > 0);

                    batteries.push(BatteryInfo {
                        name,
                        status,
                        capacity_pct,
                        power_watts,
                        cycle_count,
                        time_remaining_mins,
                    });
                }
            }
        }

        let metrics = PowerMetrics {
            ac_online,
            batteries,
        };
        self.power_cache = Some((Instant::now(), metrics.clone()));
        Ok(metrics)
    }
}

/// `(rate, now, full)` tuples in matching units; returns minutes to empty/full.
fn estimate_battery_minutes(
    status: &str,
    energy: Option<(f64, f64, Option<f64>)>,
    charge: Option<(f64, f64, Option<f64>)>,
) -> Option<u32> {
    let calc = |(rate, now, full): (f64, f64, Option<f64>)| -> Option<u32> {
        if rate <= 1000.0 {
            return None;
        }
        let hours = match status {
            "Discharging" => now / rate,
            "Charging" => (full? - now).max(0.0) / rate,
            _ => return None,
        };
        (hours.is_finite() && hours < 48.0).then(|| (hours * 60.0).round() as u32)
    };
    energy.and_then(calc).or_else(|| charge.and_then(calc))
}

fn discover_cpufreq_paths() -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir("/sys/devices/system/cpu") else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_name()
                .to_str()
                .and_then(|n| n.strip_prefix("cpu"))
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(|e| e.path().join("cpufreq/scaling_cur_freq"))
        .filter(|p| p.exists())
        .collect();
    paths.sort();
    paths
}

/// Decodes the octal escapes the kernel uses in `/proc/mounts` (`\040` space,
/// `\011` tab, `\012` newline, `\134` backslash).
fn unescape_mount_field(raw: &str) -> String {
    if !raw.contains('\\') {
        return raw.to_string();
    }
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && bytes[i + 1..i + 4]
                .iter()
                .all(|b| (b'0'..=b'7').contains(b))
        {
            let v = (bytes[i + 1] - b'0') as u32 * 64
                + (bytes[i + 2] - b'0') as u32 * 8
                + (bytes[i + 3] - b'0') as u32;
            if let Ok(b) = u8::try_from(v) {
                out.push(b);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn push_history(buf: &mut VecDeque<f32>, value: f32, max_len: usize) {
    while buf.len() >= max_len {
        buf.pop_front();
    }
    buf.push_back(value);
}

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn select_primary_sensor<'a>(
    sensors: &'a [TempSensor],
    preferred: Option<&str>,
) -> Option<&'a TempSensor> {
    if let Some(pref) = preferred
        && let Some(found) = sensors.iter().find(|s| s.id == pref || s.label == pref)
    {
        return Some(found);
    }

    let priority_keywords = ["Package id 0", "Tctl", "Tdie", "Core 0", "CPU"];
    for kw in priority_keywords {
        if let Some(found) = sensors
            .iter()
            .find(|s| s.label.contains(kw) && s.celsius > 0.0)
        {
            return Some(found);
        }
    }

    sensors
        .iter()
        .find(|s| (s.chip == "coretemp" || s.chip == "k10temp") && s.celsius > 0.0)
        .or_else(|| sensors.iter().find(|s| s.celsius > 0.0))
        .or_else(|| sensors.first())
}

fn parse_proc_stat(raw: &str) -> Vec<CpuTicks> {
    let mut out = Vec::new();
    for line in raw.lines() {
        if !line.starts_with("cpu") {
            continue;
        }
        let mut fields = line.split_whitespace();
        let Some(name) = fields.next() else { continue };
        if name != "cpu"
            && !name
                .strip_prefix("cpu")
                .is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()))
        {
            continue;
        }
        let nums: Vec<u64> = fields.filter_map(|s| s.parse::<u64>().ok()).collect();
        if nums.len() < 4 {
            continue;
        }
        let total: u64 = nums.iter().take(8).sum();
        let idle = nums.get(3).copied().unwrap_or(0) + nums.get(4).copied().unwrap_or(0);
        out.push(CpuTicks { total, idle });
    }
    out
}

fn parse_loadavg(raw: &str) -> (f32, f32, f32) {
    let mut parts = raw.split_whitespace();
    let l1 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let l5 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let l15 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    (l1, l5, l15)
}

fn parse_proc_meminfo(raw: &str) -> MemoryMetrics {
    let mut total_kb = 0u64;
    let mut free_kb = 0u64;
    let mut available_kb = None;
    let mut buffers_kb = 0u64;
    let mut cached_kb = 0u64;
    let mut sreclaimable_kb = 0u64;
    let mut swap_total_kb = 0u64;
    let mut swap_free_kb = 0u64;

    for line in raw.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let val = rest
            .split_whitespace()
            .next()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        match key {
            "MemTotal" => total_kb = val,
            "MemFree" => free_kb = val,
            "MemAvailable" => available_kb = Some(val),
            "Buffers" => buffers_kb = val,
            "Cached" => cached_kb = val,
            "SReclaimable" => sreclaimable_kb = val,
            "SwapTotal" => swap_total_kb = val,
            "SwapFree" => swap_free_kb = val,
            _ => {}
        }
    }

    let avail_kb =
        available_kb.unwrap_or_else(|| free_kb + buffers_kb + cached_kb + sreclaimable_kb);
    let used_kb = total_kb.saturating_sub(avail_kb);
    let used_pct = if total_kb > 0 {
        (used_kb as f64 / total_kb as f64 * 100.0) as f32
    } else {
        0.0
    };

    MemoryMetrics {
        total_bytes: total_kb * 1024,
        used_bytes: used_kb * 1024,
        available_bytes: avail_kb * 1024,
        cached_bytes: (cached_kb + sreclaimable_kb) * 1024,
        buffers_bytes: buffers_kb * 1024,
        swap_total_bytes: swap_total_kb * 1024,
        swap_used_bytes: swap_total_kb.saturating_sub(swap_free_kb) * 1024,
        used_pct: used_pct.clamp(0.0, 100.0),
        history: Vec::new(),
    }
}

fn parse_proc_net_dev(raw: &str) -> BTreeMap<String, NetPrev> {
    let mut map = BTreeMap::new();
    for line in raw.lines().skip(2) {
        let Some((iface, rest)) = line.split_once(':') else {
            continue;
        };
        let name = iface.trim().to_string();
        let nums: Vec<u64> = rest
            .split_whitespace()
            .filter_map(|s| s.parse().ok())
            .collect();
        if nums.len() >= 9 {
            map.insert(
                name,
                NetPrev {
                    rx_bytes: nums[0],
                    tx_bytes: nums[8],
                },
            );
        }
    }
    map
}

pub fn is_virtual_interface(name: &str) -> bool {
    name == "lo"
        || name.starts_with("docker")
        || name.starts_with("br-")
        || name.starts_with("veth")
        || name.starts_with("virbr")
        || name.starts_with("tun")
        || name.starts_with("tap")
        || name.starts_with("tailscale")
        || name.starts_with("wg")
}

fn is_pseudo_fs(fs_type: &str, mount: &str) -> bool {
    matches!(
        fs_type,
        "proc"
            | "sysfs"
            | "tmpfs"
            | "devtmpfs"
            | "devpts"
            | "cgroup"
            | "cgroup2"
            | "overlay"
            | "squashfs"
            | "pstore"
            | "securityfs"
            | "debugfs"
            | "tracefs"
            | "efivarfs"
            | "configfs"
            | "fusectl"
            | "hugetlbfs"
            | "mqueue"
            | "bpf"
            | "nsfs"
            | "autofs"
            | "ramfs"
            | "fuse.portal"
            | "fuse.gvfsd-fuse"
            | "binfmt_misc"
            | "rpc_pipefs"
    ) || mount.starts_with("/snap/")
        || mount.starts_with("/sys")
        || mount.starts_with("/proc")
        || mount.starts_with("/dev")
        || mount.starts_with("/run/docker")
}

fn statvfs_volume(mount: &str, device: &str, fs_type: &str) -> Option<DiskVolume> {
    let c_mount = CString::new(mount).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_mount.as_ptr(), &mut stat) };
    if rc != 0 {
        return None;
    }
    let frsize = if stat.f_frsize > 0 {
        stat.f_frsize
    } else {
        stat.f_bsize
    };
    let total = stat.f_blocks.saturating_mul(frsize);
    let avail = stat.f_bavail.saturating_mul(frsize);
    let free = stat.f_bfree.saturating_mul(frsize);
    let used = total.saturating_sub(free);
    let non_root_total = used.saturating_add(avail);
    let used_pct = if non_root_total > 0 {
        (used as f64 / non_root_total as f64 * 100.0) as f32
    } else {
        0.0
    };

    Some(DiskVolume {
        mount_point: mount.to_string(),
        device: device.to_string(),
        fs_type: fs_type.to_string(),
        total_bytes: total,
        used_bytes: used,
        available_bytes: avail,
        used_pct: used_pct.clamp(0.0, 100.0),
    })
}

fn detect_local_ipv4(preferred_iface: Option<&str>) -> Option<String> {
    let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut ifap) } != 0 || ifap.is_null() {
        return None;
    }

    let mut fallback: Option<String> = None;
    let mut preferred: Option<String> = None;
    let mut cur = ifap;

    while !cur.is_null() {
        let ifa = unsafe { &*cur };
        if !ifa.ifa_addr.is_null() && !ifa.ifa_name.is_null() {
            let family = unsafe { (*ifa.ifa_addr).sa_family as i32 };
            if family == libc::AF_INET {
                let name = unsafe { CStr::from_ptr(ifa.ifa_name) }
                    .to_string_lossy()
                    .into_owned();
                if !is_virtual_interface(&name) {
                    let sin = unsafe { &*(ifa.ifa_addr as *const libc::sockaddr_in) };
                    let ip =
                        std::net::Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr)).to_string();
                    if preferred_iface == Some(name.as_str()) {
                        preferred = Some(ip);
                        break;
                    }
                    if fallback.is_none() {
                        fallback = Some(ip);
                    }
                }
            }
        }
        cur = ifa.ifa_next;
    }

    unsafe { libc::freeifaddrs(ifap) };
    preferred.or(fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_stat_and_meminfo() {
        let stat = "cpu  100 10 50 800 40 0 0 0 0 0\ncpu0 50 5 25 400 20 0 0 0 0 0\n";
        let ticks = parse_proc_stat(stat);
        assert_eq!(ticks.len(), 2);
        assert_eq!(ticks[0].total, 1000);
        assert_eq!(ticks[0].idle, 840);

        let mem = "MemTotal:       8000000 kB\nMemFree:        1000000 kB\nMemAvailable:   3000000 kB\nBuffers:         200000 kB\nCached:         1500000 kB\nSwapTotal:      2000000 kB\nSwapFree:       1900000 kB\n";
        let parsed = parse_proc_meminfo(mem);
        assert!((parsed.used_pct - 62.5).abs() < 0.1);
        assert_eq!(parsed.swap_used_bytes, 100_000 * 1024);
    }

    #[test]
    fn decodes_proc_mounts_octal_escapes() {
        assert_eq!(
            unescape_mount_field("/run/media/u/New\\040Volume"),
            "/run/media/u/New Volume"
        );
        assert_eq!(unescape_mount_field("/mnt/a\\011b\\134c"), "/mnt/a\tb\\c");
        assert_eq!(unescape_mount_field("/plain"), "/plain");
        assert_eq!(unescape_mount_field("/trailing\\04"), "/trailing\\04");
    }

    #[test]
    fn estimates_battery_time_from_energy_or_charge() {
        // 30 Wh left at 10 W => 180 min
        assert_eq!(
            estimate_battery_minutes("Discharging", Some((10e6, 30e6, Some(50e6))), None),
            Some(180)
        );
        // Charge-only battery: 2000 mAh left at 1000 mA => 120 min
        assert_eq!(
            estimate_battery_minutes("Discharging", None, Some((1e6, 2e6, Some(4e6)))),
            Some(120)
        );
        // Charging: (4000-1000) mAh at 1500 mA => 120 min
        assert_eq!(
            estimate_battery_minutes("Charging", None, Some((1.5e6, 1e6, Some(4e6)))),
            Some(120)
        );
        assert_eq!(
            estimate_battery_minutes("Not charging", Some((10e6, 30e6, None)), None),
            None
        );
    }

    #[test]
    fn filters_virtual_interfaces_correctly() {
        assert!(is_virtual_interface("lo"));
        assert!(is_virtual_interface("docker0"));
        assert!(is_virtual_interface("veth47ad1e7"));
        assert!(is_virtual_interface("br-210842fd7ee1"));
        assert!(is_virtual_interface("tailscale0"));
        assert!(!is_virtual_interface("wlp3s0"));
        assert!(!is_virtual_interface("enp2s0"));
    }

    #[test]
    fn prefers_cpu_package_sensor_over_acpi() {
        let sensors = vec![
            TempSensor {
                id: "hwmon1:temp1".into(),
                chip: "acpitz".into(),
                label: "acpitz temp1".into(),
                celsius: 43.0,
                high_celsius: None,
                crit_celsius: None,
            },
            TempSensor {
                id: "hwmon5:temp1".into(),
                chip: "coretemp".into(),
                label: "Package id 0".into(),
                celsius: 52.0,
                high_celsius: None,
                crit_celsius: None,
            },
        ];
        let best = select_primary_sensor(&sensors, None).unwrap();
        assert_eq!(best.label, "Package id 0");
        assert_eq!(best.celsius, 52.0);
    }
}
