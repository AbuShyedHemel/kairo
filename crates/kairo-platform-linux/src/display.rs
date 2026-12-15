// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::{Result, bail};
use kairo_core::metrics::DisplayMonitor;
use kairo_platform::DisplayBackend;
use std::fs;
use std::path::Path;
use std::process::Command;

pub struct LinuxDisplayBackend;

impl Default for LinuxDisplayBackend {
    fn default() -> Self {
        Self
    }
}

impl LinuxDisplayBackend {
    pub fn new() -> Self {
        Self
    }
}

impl DisplayBackend for LinuxDisplayBackend {
    fn list_monitors(&self, include_ddc: bool) -> Result<Vec<DisplayMonitor>> {
        let mut monitors = Vec::new();

        if let Ok(entries) = fs::read_dir("/sys/class/backlight") {
            for entry in entries.filter_map(Result::ok) {
                let dir = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                let cur = read_u32(&dir.join("brightness")).unwrap_or(0);
                let max = read_u32(&dir.join("max_brightness")).unwrap_or(100).max(1);
                let pct = ((cur as f32 / max as f32) * 100.0).round() as u32;
                monitors.push(DisplayMonitor {
                    id: format!("backlight:{name}"),
                    name: format!("Built-in Display ({name})"),
                    is_internal: true,
                    brightness_pct: pct.min(100),
                    raw_current: cur,
                    raw_max: max,
                });
            }
        }

        if include_ddc && let Ok(ddc) = detect_ddc_monitors() {
            monitors.extend(ddc);
        }

        Ok(monitors)
    }

    fn set_brightness(&self, monitor_id: &str, pct: u32) -> Result<()> {
        let pct = pct.min(100);
        if let Some(dev) = monitor_id.strip_prefix("backlight:") {
            let max = read_u32(
                Path::new("/sys/class/backlight")
                    .join(dev)
                    .join("max_brightness")
                    .as_path(),
            )
            .unwrap_or(100)
            .max(1);
            let raw = ((pct as f32 / 100.0) * max as f32).round() as u32;
            let dev_owned = dev.to_string();
            return std::thread::spawn(move || -> Result<()> {
                let conn = zbus::blocking::Connection::system()?;
                let mgr = zbus::blocking::Proxy::new(
                    &conn,
                    "org.freedesktop.login1",
                    "/org/freedesktop/login1",
                    "org.freedesktop.login1.Manager",
                )?;
                let session_path: zbus::zvariant::OwnedObjectPath =
                    mgr.call("GetSession", &("auto",))?;
                let session = zbus::blocking::Proxy::new(
                    &conn,
                    "org.freedesktop.login1",
                    session_path.as_str(),
                    "org.freedesktop.login1.Session",
                )?;
                let _: () =
                    session.call("SetBrightness", &("backlight", dev_owned.as_str(), raw))?;
                Ok(())
            })
            .join()
            .map_err(|_| anyhow::anyhow!("Brightness D-Bus thread panicked"))?;
        }

        if let Some(disp) = monitor_id.strip_prefix("ddc:") {
            let status = Command::new("ddcutil")
                .args(["setvcp", "10", &pct.to_string(), "--display", disp])
                .status()?;
            if !status.success() {
                bail!("ddcutil setvcp failed for display {disp}");
            }
            return Ok(());
        }

        bail!("Unknown monitor id: {monitor_id}");
    }
}

fn read_u32(path: &Path) -> Option<u32> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn detect_ddc_monitors() -> Result<Vec<DisplayMonitor>> {
    let out = Command::new("ddcutil")
        .args(["detect", "--brief"])
        .output()?;
    if !out.status.success() {
        return Ok(Vec::new());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut monitors = Vec::new();
    let mut current_disp: Option<String> = None;

    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Display ") {
            current_disp = rest.split_whitespace().next().map(ToString::to_string);
        } else if trimmed.starts_with("Monitor:")
            && let Some(disp_num) = current_disp.take()
        {
            let name = trimmed.trim_start_matches("Monitor:").trim().to_string();
            let pct = query_ddc_brightness(&disp_num).unwrap_or(50);
            monitors.push(DisplayMonitor {
                id: format!("ddc:{disp_num}"),
                name: if name.is_empty() {
                    format!("External Display {disp_num}")
                } else {
                    name
                },
                is_internal: false,
                brightness_pct: pct,
                raw_current: pct,
                raw_max: 100,
            });
        }
    }
    Ok(monitors)
}

fn query_ddc_brightness(display_num: &str) -> Option<u32> {
    let out = Command::new("ddcutil")
        .args(["getvcp", "10", "--display", display_num, "--brief"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    // Format: "VCP 10 C 65 100"
    let s = String::from_utf8_lossy(&out.stdout);
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.len() >= 5 && parts[0] == "VCP" {
        parts[3].parse::<u32>().ok()
    } else {
        None
    }
}
