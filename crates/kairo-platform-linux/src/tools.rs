// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::{Result, bail};
use kairo_core::config::KairoConfig;
use kairo_core::features::{SystemCapability, features_using_capability};
use kairo_core::metrics::{CapabilityReport, CleanerTarget, ColorPickResult, QuickToggleState};
use kairo_platform::PowerAndToolsBackend;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use zbus::zvariant::Value;

pub struct LinuxPowerAndTools;

impl Default for LinuxPowerAndTools {
    fn default() -> Self {
        Self
    }
}

impl LinuxPowerAndTools {
    pub fn new() -> Self {
        Self
    }
}

fn run_off_tokio<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    std::thread::spawn(f)
        .join()
        .map_err(|_| anyhow::anyhow!("D-Bus worker thread panicked"))?
}

impl PowerAndToolsBackend for LinuxPowerAndTools {
    fn set_keep_awake(&self, active: bool, reason: &str) -> Result<Option<u32>> {
        if !active {
            return Ok(None);
        }
        let reason_owned = reason.to_string();
        run_off_tokio(move || {
            let conn = zbus::blocking::Connection::session()?;
            // Try GNOME SessionManager Inhibit first (inhibits idle + suspend = flags 12)
            if let Ok(proxy) = zbus::blocking::Proxy::new(
                &conn,
                "org.gnome.SessionManager",
                "/org/gnome/SessionManager",
                "org.gnome.SessionManager",
            ) && let Ok(cookie) = proxy.call::<_, _, u32>(
                "Inhibit",
                &(
                    "io.github.abushyedhemel.Kairo",
                    0u32,
                    reason_owned.as_str(),
                    12u32,
                ),
            ) {
                return Ok(Some(cookie));
            }

            // Standard Freedesktop ScreenSaver fallback (KDE/XFCE/Cinnamon)
            let proxy = zbus::blocking::Proxy::new(
                &conn,
                "org.freedesktop.ScreenSaver",
                "/org/freedesktop/ScreenSaver",
                "org.freedesktop.ScreenSaver",
            )?;
            let cookie: u32 = proxy.call("Inhibit", &("Kairo", reason_owned.as_str()))?;
            Ok(Some(cookie))
        })
    }

    fn release_keep_awake(&self, cookie: u32) -> Result<()> {
        run_off_tokio(move || {
            let conn = zbus::blocking::Connection::session()?;
            if let Ok(proxy) = zbus::blocking::Proxy::new(
                &conn,
                "org.gnome.SessionManager",
                "/org/gnome/SessionManager",
                "org.gnome.SessionManager",
            ) && proxy.call::<_, _, ()>("Uninhibit", &(cookie,)).is_ok()
            {
                return Ok(());
            }

            let proxy = zbus::blocking::Proxy::new(
                &conn,
                "org.freedesktop.ScreenSaver",
                "/org/freedesktop/ScreenSaver",
                "org.freedesktop.ScreenSaver",
            )?;
            let _: () = proxy.call("UnInhibit", &(cookie,))?;
            Ok(())
        })
    }

    fn quick_toggle_state(&self) -> Result<QuickToggleState> {
        let dark_mode = Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "color-scheme"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains("prefer-dark"))
            .unwrap_or(false);

        let dnd_enabled = Command::new("gsettings")
            .args(["get", "org.gnome.desktop.notifications", "show-banners"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "false")
            .unwrap_or(false);

        let power_profile = Command::new("powerprofilesctl")
            .arg("get")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());

        let bluetooth_powered = Command::new("bluetoothctl")
            .arg("show")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).contains("Powered: yes"));

        Ok(QuickToggleState {
            dark_mode,
            dnd_enabled,
            power_profile,
            bluetooth_powered,
        })
    }

    fn run_quick_toggle(&self, action: &str) -> Result<()> {
        match action {
            "toggle-dark-mode" => {
                let st = self.quick_toggle_state()?;
                let next = if st.dark_mode {
                    "default"
                } else {
                    "prefer-dark"
                };
                let gtk_theme = if st.dark_mode { "Yaru" } else { "Yaru-dark" };
                let _ = Command::new("gsettings")
                    .args(["set", "org.gnome.desktop.interface", "color-scheme", next])
                    .status();
                let _ = Command::new("gsettings")
                    .args(["set", "org.gnome.desktop.interface", "gtk-theme", gtk_theme])
                    .status();
            }
            "toggle-dnd" => {
                let st = self.quick_toggle_state()?;
                let show_banners = if st.dnd_enabled { "true" } else { "false" };
                let _ = Command::new("gsettings")
                    .args([
                        "set",
                        "org.gnome.desktop.notifications",
                        "show-banners",
                        show_banners,
                    ])
                    .status();
            }
            "cycle-power-profile" => {
                let current = self.quick_toggle_state()?.power_profile.unwrap_or_default();
                let next = match current.as_str() {
                    "power-saver" => "balanced",
                    "balanced" => "performance",
                    _ => "power-saver",
                };
                let _ = Command::new("powerprofilesctl")
                    .args(["set", next])
                    .status();
            }
            "toggle-bluetooth" => {
                let powered = self
                    .quick_toggle_state()?
                    .bluetooth_powered
                    .unwrap_or(false);
                let _ = Command::new("bluetoothctl")
                    .args(["power", if powered { "off" } else { "on" }])
                    .status();
            }
            "lock-screen" => {
                let _ = Command::new("loginctl").arg("lock-session").status();
            }
            "empty-trash" => {
                let _ = Command::new("gio").args(["trash", "--empty"]).status();
            }
            other => bail!("Unknown quick toggle action: {other}"),
        }
        Ok(())
    }

    fn pick_color(&self) -> Result<ColorPickResult> {
        run_off_tokio(|| {
            let conn = zbus::blocking::Connection::session()?;
            let portal = zbus::blocking::Proxy::new(
                &conn,
                "org.freedesktop.portal.Desktop",
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.Screenshot",
            )?;
            let token = format!("kairo_{}", std::process::id());
            let mut opts: HashMap<&str, Value<'_>> = HashMap::new();
            opts.insert("handle_token", Value::from(token.as_str()));

            let req_path: zbus::zvariant::OwnedObjectPath =
                portal.call("PickColor", &("", opts))?;
            let req_proxy = zbus::blocking::Proxy::new(
                &conn,
                "org.freedesktop.portal.Desktop",
                req_path.as_str(),
                "org.freedesktop.portal.Request",
            )?;
            let mut stream = req_proxy.receive_signal("Response")?;
            let Some(msg) = stream.next() else {
                bail!("Portal PickColor canceled");
            };
            let (code, results): (u32, HashMap<String, zbus::zvariant::OwnedValue>) =
                msg.body().deserialize()?;
            if code != 0 {
                bail!("Color picker canceled");
            }
            let color_val = results
                .get("color")
                .ok_or_else(|| anyhow::anyhow!("Portal response missing color"))?;
            let (r, g, b): (f64, f64, f64) = color_val.clone().try_into()?;
            Ok(format_srgb_color(r, g, b))
        })
    }

    fn take_screenshot(&self) -> Result<Option<String>> {
        run_off_tokio(|| {
            let conn = zbus::blocking::Connection::session()?;
            let portal = zbus::blocking::Proxy::new(
                &conn,
                "org.freedesktop.portal.Desktop",
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.Screenshot",
            )?;
            let mut opts: HashMap<&str, Value<'_>> = HashMap::new();
            opts.insert("interactive", Value::from(true));
            let req_path: zbus::zvariant::OwnedObjectPath =
                portal.call("Screenshot", &("", opts))?;
            let req_proxy = zbus::blocking::Proxy::new(
                &conn,
                "org.freedesktop.portal.Desktop",
                req_path.as_str(),
                "org.freedesktop.portal.Request",
            )?;
            let mut stream = req_proxy.receive_signal("Response")?;
            if let Some(msg) = stream.next() {
                let (code, results): (u32, HashMap<String, zbus::zvariant::OwnedValue>) =
                    msg.body().deserialize()?;
                if code == 0
                    && let Some(uri_val) = results.get("uri")
                    && let Ok(uri) = String::try_from(uri_val.clone())
                {
                    return Ok(Some(uri));
                }
            }
            Ok(None)
        })
    }

    fn send_notification(&self, title: &str, body: &str) -> Result<()> {
        let title_owned = title.to_string();
        let body_owned = body.to_string();
        run_off_tokio(move || {
            let conn = zbus::blocking::Connection::session()?;
            let proxy = zbus::blocking::Proxy::new(
                &conn,
                "org.freedesktop.Notifications",
                "/org/freedesktop/Notifications",
                "org.freedesktop.Notifications",
            )?;
            let actions: Vec<&str> = Vec::new();
            let hints: HashMap<&str, Value<'_>> = HashMap::new();
            let _: u32 = proxy.call(
                "Notify",
                &(
                    "Kairo",
                    0u32,
                    "io.github.abushyedhemel.Kairo",
                    title_owned.as_str(),
                    body_owned.as_str(),
                    actions,
                    hints,
                    4000i32,
                ),
            )?;
            Ok(())
        })
    }

    fn scan_cleaner_targets(&self) -> Result<Vec<CleanerTarget>> {
        let specs = cleaner_target_specs();
        let mut out = Vec::with_capacity(specs.len());
        for (id, title, desc, path) in specs {
            let (bytes, count) = dir_size_and_count(&path);
            out.push(CleanerTarget {
                id: id.to_string(),
                title: title.to_string(),
                path: path.to_string_lossy().into_owned(),
                description: desc.to_string(),
                bytes,
                item_count: count,
            });
        }
        Ok(out)
    }

    fn clean_target(&self, target_id: &str) -> Result<u64> {
        let specs = cleaner_target_specs();
        let Some((_, _, _, target_path)) = specs.into_iter().find(|(id, _, _, _)| *id == target_id)
        else {
            bail!("Unknown cleaner target: {target_id}");
        };

        if target_id == "user-trash" {
            let (before, _) = dir_size_and_count(&target_path);
            let _ = Command::new("gio").args(["trash", "--empty"]).status();
            let (after, _) = dir_size_and_count(&target_path);
            return Ok(before.saturating_sub(after));
        }

        clear_directory_contents_safely(&target_path)
    }

    fn inspect_capabilities(&self, config: &KairoConfig) -> Vec<CapabilityReport> {
        SystemCapability::all()
            .iter()
            .map(|cap| {
                let used_by: Vec<String> =
                    features_using_capability(*cap, &config.enabled_features)
                        .into_iter()
                        .map(|d| d.title.to_string())
                        .collect();
                let (available, detail) = probe_capability(*cap);
                CapabilityReport {
                    id: format!("{cap:?}"),
                    title: cap.title().to_string(),
                    description: cap.description().to_string(),
                    available,
                    detail,
                    used_by,
                }
            })
            .collect()
    }
}

pub fn format_srgb_color(r: f64, g: f64, b: f64) -> ColorPickResult {
    let r8 = (r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g8 = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b8 = (b.clamp(0.0, 1.0) * 255.0).round() as u8;
    let hex = format!("#{r8:02X}{g8:02X}{b8:02X}");
    let rgb = format!("rgb({r8}, {g8}, {b8})");

    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let (h, s) = if (max - min).abs() < f64::EPSILON {
        (0.0, 0.0)
    } else {
        let d = max - min;
        let s = if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        let mut h = if (max - r).abs() < f64::EPSILON {
            (g - b) / d + if g < b { 6.0 } else { 0.0 }
        } else if (max - g).abs() < f64::EPSILON {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        h /= 6.0;
        (h * 360.0, s * 100.0)
    };

    let hsl = format!("hsl({:.0}, {:.0}%, {:.0}%)", h, s, l * 100.0);
    ColorPickResult { hex, rgb, hsl }
}

fn cleaner_target_specs() -> Vec<(&'static str, &'static str, &'static str, PathBuf)> {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/tmp"));
    let cache = dirs::cache_dir().unwrap_or_else(|| home.join(".cache"));
    let data = dirs::data_local_dir().unwrap_or_else(|| home.join(".local/share"));

    vec![
        (
            "thumbnails",
            "Desktop Thumbnail Cache",
            "Cached image and video thumbnails generated by file managers.",
            cache.join("thumbnails"),
        ),
        (
            "user-trash",
            "User Trash",
            "Files moved to the desktop Trash awaiting permanent deletion.",
            data.join("Trash/files"),
        ),
        (
            "pip-cache",
            "Python pip Cache",
            "Downloaded wheels and HTTP cache under ~/.cache/pip.",
            cache.join("pip"),
        ),
        (
            "npm-cache",
            "npm Cache",
            "Cached Node packages under ~/.npm/_cacache.",
            home.join(".npm/_cacache"),
        ),
    ]
}

fn dir_size_and_count(root: &Path) -> (u64, usize) {
    if !root.exists() {
        return (0, 0);
    }
    let mut bytes = 0u64;
    let mut count = 0usize;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                bytes = bytes.saturating_add(meta.len());
                count += 1;
            }
        }
    }
    (bytes, count)
}

fn clear_directory_contents_safely(root: &Path) -> Result<u64> {
    let home = dirs::home_dir().ok_or_else(|| anyhow::anyhow!("Missing HOME dir"))?;
    if !root.starts_with(&home) {
        bail!("Refusing to delete outside user HOME directory");
    }
    if !root.exists() {
        return Ok(0);
    }
    let (before, _) = dir_size_and_count(root);
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let p = entry.path();
        let meta = fs::symlink_metadata(&p)?;
        if meta.file_type().is_symlink() {
            let _ = fs::remove_file(&p);
        } else if meta.is_dir() {
            let _ = fs::remove_dir_all(&p);
        } else {
            let _ = fs::remove_file(&p);
        }
    }
    let (after, _) = dir_size_and_count(root);
    Ok(before.saturating_sub(after))
}

fn binary_exists(name: &str) -> bool {
    Command::new("which")
        .arg(name)
        .output()
        .is_ok_and(|o| o.status.success())
}

fn probe_capability(cap: SystemCapability) -> (bool, String) {
    match cap {
        SystemCapability::ProcfsRead => (Path::new("/proc/stat").exists(), "/proc readable".into()),
        SystemCapability::SysfsSensors => (
            Path::new("/sys/class/hwmon").exists(),
            "hwmon & power_supply detected".into(),
        ),
        SystemCapability::ClipboardAccess => {
            let wl = binary_exists("wl-paste");
            let xclip = binary_exists("xclip");
            (
                wl || xclip,
                format!("wl-paste: {}, xclip: {}", yes_no(wl), yes_no(xclip)),
            )
        }
        SystemCapability::PipeWireControl => {
            let ok = binary_exists("pw-dump") && binary_exists("wpctl");
            (
                ok,
                if ok {
                    "pw-dump + wpctl ready".into()
                } else {
                    "Missing pw-dump/wpctl".into()
                },
            )
        }
        SystemCapability::PortalInhibit => (true, "XDG / ScreenSaver D-Bus ready".into()),
        SystemCapability::LogindBacklight => {
            let has_bl = fs::read_dir("/sys/class/backlight").is_ok_and(|mut r| r.next().is_some());
            (
                has_bl,
                if has_bl {
                    "Internal backlight via logind".into()
                } else {
                    "No internal backlight sysfs node".into()
                },
            )
        }
        SystemCapability::DdcutilI2c => {
            let ok = binary_exists("ddcutil");
            (
                ok,
                if ok {
                    "ddcutil installed".into()
                } else {
                    "Optional: install ddcutil for external monitors".into()
                },
            )
        }
        SystemCapability::PortalScreenshot => {
            (true, "xdg-desktop-portal Screenshot/PickColor".into())
        }
        SystemCapability::DesktopSettings => {
            let ok = binary_exists("gsettings");
            (
                ok,
                if ok {
                    "gsettings / loginctl ready".into()
                } else {
                    "gsettings missing".into()
                },
            )
        }
        SystemCapability::UserCacheWrite => (true, "Local ~/.local/share/kairo writable".into()),
        SystemCapability::AiToolLogs => {
            let found: Vec<String> = kairo_core::ai_usage::default_claude_roots()
                .into_iter()
                .filter(|p| p.is_dir())
                .map(|p| p.display().to_string())
                .collect();
            if found.is_empty() {
                (
                    false,
                    "No Claude Code logs found (~/.claude/projects)".into(),
                )
            } else {
                (true, format!("Claude Code logs: {}", found.join(", ")))
            }
        }
    }
}

fn yes_no(v: bool) -> &'static str {
    if v { "yes" } else { "no" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_srgb_floats_to_hex_rgb_hsl() {
        let res = format_srgb_color(0.22, 0.74, 0.97);
        assert_eq!(res.hex, "#38BDF7");
        assert_eq!(res.rgb, "rgb(56, 189, 247)");
        assert!(res.hsl.starts_with("hsl("));
    }

    #[test]
    fn refuses_cleaning_outside_home() {
        let err = clear_directory_contents_safely(Path::new("/tmp/kairo-not-home")).unwrap_err();
        assert!(err.to_string().contains("outside user HOME"));
    }
}
