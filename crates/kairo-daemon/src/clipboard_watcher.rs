// SPDX-License-Identifier: GPL-3.0-or-later

use crate::dbus_api::KairoDbusService;
use crate::state::DaemonState;
use kairo_core::features::KairoFeature;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zbus::Connection;

/// Lightweight clipboard watcher.
/// On GNOME Wayland, `kairo@abushyedhemel.github.io` pushes `Meta.Selection`
/// events directly over D-Bus with zero polling.
/// As a universal fallback for non-GNOME Wayland & X11 sessions, this loop
/// wakes gently when ClipboardHistory is enabled and checks clipboard contents.
pub async fn run_clipboard_watcher(
    state: Arc<Mutex<DaemonState>>,
    conn: Connection,
    gnome_extension_active: bool,
) {
    if gnome_extension_active {
        // GNOME Top-Bar Bridge Extension forwards Meta.Selection events over D-Bus
        // with zero subprocess polling needed.
        return;
    }

    let has_wl_paste = Command::new("which")
        .arg("wl-paste")
        .output()
        .is_ok_and(|o| o.status.success());
    let has_xclip = Command::new("which")
        .arg("xclip")
        .output()
        .is_ok_and(|o| o.status.success());
    let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();

    let mut last_seen = String::new();

    loop {
        let (enabled, private_mode) = {
            let guard = state.lock().unwrap();
            (
                guard.config.is_enabled(KairoFeature::ClipboardHistory),
                guard.config.clipboard.private_mode,
            )
        };

        if !enabled || private_mode {
            tokio::time::sleep(Duration::from_secs(3)).await;
            continue;
        }

        let captured = tokio::task::spawn_blocking(move || -> Option<String> {
            if is_wayland && has_wl_paste {
                let out = run_with_timeout("wl-paste", &["-n", "--type", "text/plain"])?;
                if !out.is_empty() {
                    return Some(out);
                }
            }
            if has_xclip {
                let out = run_with_timeout("xclip", &["-o", "-selection", "clipboard"])?;
                if !out.is_empty() {
                    return Some(out);
                }
            }
            None
        })
        .await
        .ok()
        .flatten();

        if let Some(text) = captured
            && text != last_seen
        {
            last_seen = text.clone();
            let (changed, count) = {
                let mut guard = state.lock().unwrap();
                let ok = guard.push_clipboard_text(&text, "").unwrap_or(false);
                (ok, guard.snapshot.clipboard_count as u32)
            };
            if changed
                && let Ok(iface) = conn
                    .object_server()
                    .interface::<_, KairoDbusService>("/io/github/abushyedhemel/Kairo/Daemon")
                    .await
            {
                let _ = KairoDbusService::clipboard_changed(iface.signal_emitter(), count).await;
            }
        }

        tokio::time::sleep(Duration::from_millis(1200)).await;
    }
}

fn run_with_timeout(bin: &str, args: &[&str]) -> Option<String> {
    use std::io::Read;
    let mut child = Command::new(bin)
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let deadline = std::time::Instant::now() + Duration::from_millis(600);
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            if !status.success() {
                return None;
            }
            let mut buf = String::new();
            if let Some(mut out) = child.stdout.take() {
                let _ = out.read_to_string(&mut buf);
            }
            return Some(buf);
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}
