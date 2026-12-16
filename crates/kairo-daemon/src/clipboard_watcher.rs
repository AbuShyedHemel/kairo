// SPDX-License-Identifier: GPL-3.0-or-later

use crate::dbus_api::KairoDbusService;
use crate::state::DaemonState;
use kairo_core::features::KairoFeature;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tracing::info;
use zbus::Connection;

/// Lightweight clipboard watcher.
/// - On GNOME Wayland with `kairo@abushyedhemel.github.io`, Meta.Selection pushes events over D-Bus.
/// - On Wayland compositors advertising `zwlr_data_control_manager_v1` or `ext_data_control_manager_v1`,
///   `wl-paste` operates windowlessly.
/// - On GNOME Wayland without data-control, invoking `wl-paste` creates transient Wayland windows
///   every poll that trip window focus & Ubuntu Dock intellihide — so `wl-paste` is NEVER polled there;
///   only windowless `xclip` (if XWayland `DISPLAY` is active) is used safely until the extension connects.
pub async fn run_clipboard_watcher(
    state: Arc<Mutex<DaemonState>>,
    conn: Connection,
    gnome_extension_active: bool,
) {
    if gnome_extension_active {
        return;
    }

    let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let has_data_control = is_wayland && wayland_supports_data_control();
    let has_wl_paste = has_data_control
        && Command::new("which")
            .arg("wl-paste")
            .output()
            .is_ok_and(|o| o.status.success());
    let has_x11_display = std::env::var_os("DISPLAY").is_some();
    let has_xclip = has_x11_display
        && Command::new("which")
            .arg("xclip")
            .output()
            .is_ok_and(|o| o.status.success());

    if is_wayland && !has_data_control {
        info!(
            "Wayland compositor lacks wlr/ext data-control (e.g. GNOME Mutter); skipping wl-paste polling to avoid phantom windows and dock focus triggers"
        );
    }

    let mut last_seen = String::new();

    loop {
        let (enabled, private_mode, ext_connected) = {
            let guard = state.lock().unwrap();
            (
                guard.config.is_enabled(KairoFeature::ClipboardHistory),
                guard.config.clipboard.private_mode,
                guard.extension_clipboard_active,
            )
        };

        if ext_connected {
            return;
        }

        if !enabled || private_mode || (!has_wl_paste && !has_xclip) {
            tokio::time::sleep(Duration::from_secs(3)).await;
            continue;
        }

        let captured = tokio::task::spawn_blocking(move || -> Option<String> {
            if has_wl_paste {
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

        tokio::time::sleep(Duration::from_millis(2000)).await;
    }
}

fn wayland_socket_path() -> Option<PathBuf> {
    let disp = std::env::var_os("WAYLAND_DISPLAY")?;
    let disp_path = PathBuf::from(&disp);
    if disp_path.is_absolute() {
        return Some(disp_path);
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
    Some(PathBuf::from(runtime).join(disp_path))
}

/// Inspects advertised Wayland globals over raw wire protocol with zero popup surfaces.
fn wayland_supports_data_control() -> bool {
    let Some(sock_path) = wayland_socket_path() else {
        return false;
    };
    let Ok(mut stream) = UnixStream::connect(sock_path) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));

    // wl_display(1)::get_registry(opcode=1, new_id=2) + wl_display(1)::sync(opcode=0, new_id=3)
    let mut req = [0u8; 24];
    req[0..4].copy_from_slice(&1u32.to_ne_bytes());
    req[4..8].copy_from_slice(&((12u32 << 16) | 1).to_ne_bytes());
    req[8..12].copy_from_slice(&2u32.to_ne_bytes());
    req[12..16].copy_from_slice(&1u32.to_ne_bytes());
    req[16..20].copy_from_slice(&(12u32 << 16).to_ne_bytes());
    req[20..24].copy_from_slice(&3u32.to_ne_bytes());

    if stream.write_all(&req).is_err() {
        return false;
    }

    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 2048];
    let mut offset = 0usize;

    loop {
        while buf.len().saturating_sub(offset) >= 8 {
            let hdr_slice = &buf[offset..offset + 8];
            let obj = u32::from_ne_bytes(hdr_slice[0..4].try_into().unwrap());
            let hdr = u32::from_ne_bytes(hdr_slice[4..8].try_into().unwrap());
            let size = (hdr >> 16) as usize;
            let opcode = (hdr & 0xffff) as u16;
            if size < 8 {
                return false;
            }
            if buf.len().saturating_sub(offset) < size {
                break;
            }
            let payload = &buf[offset + 8..offset + size];
            if obj == 2
                && opcode == 0
                && let Some(iface) = parse_registry_global_interface(payload)
                && matches!(
                    iface,
                    "zwlr_data_control_manager_v1" | "ext_data_control_manager_v1"
                )
            {
                return true;
            }
            if obj == 3 && opcode == 0 {
                return false;
            }
            offset += size;
        }

        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return false,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
}

fn parse_registry_global_interface(payload: &[u8]) -> Option<&str> {
    if payload.len() < 8 {
        return None;
    }
    let slen = u32::from_ne_bytes(payload[4..8].try_into().ok()?) as usize;
    if slen == 0 || payload.len() < 8 + slen {
        return None;
    }
    let raw = &payload[8..8 + slen];
    let text = raw.split(|b| *b == 0).next()?;
    std::str::from_utf8(text).ok()
}

fn run_with_timeout(bin: &str, args: &[&str]) -> Option<String> {
    let mut child = Command::new(bin)
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    // Drain stdout on a helper thread *while* the child runs: reading only after
    // exit deadlocks once the clipboard exceeds the 64 KiB pipe buffer, which made
    // large copies time out and silently vanish from history.
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(move || {
            let mut buf = Vec::new();
            let _ = stdout.read_to_end(&mut buf);
            let _ = tx.send(buf);
        });
    let deadline = std::time::Instant::now() + Duration::from_millis(1500);
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            let buf = rx
                .recv_timeout(Duration::from_millis(250))
                .unwrap_or_default();
            if !status.success() {
                return None;
            }
            return Some(String::from_utf8_lossy(&buf).into_owned());
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_output_larger_than_pipe_buffer() {
        // 300 KB is far beyond the 64 KiB pipe buffer that used to deadlock capture.
        let out = run_with_timeout("sh", &["-c", "head -c 300000 /dev/zero | tr '\\0' a"])
            .expect("large output should be captured");
        assert_eq!(out.len(), 300_000);
        assert!(run_with_timeout("sh", &["-c", "exit 1"]).is_none());
    }

    #[test]
    fn parses_wayland_registry_global_interface_name() {
        let mut payload = Vec::new();
        payload.extend_from_slice(&42u32.to_ne_bytes());
        let name = b"zwlr_data_control_manager_v1\0";
        payload.extend_from_slice(&(name.len() as u32).to_ne_bytes());
        payload.extend_from_slice(name);
        while payload.len() % 4 != 0 {
            payload.push(0);
        }
        payload.extend_from_slice(&2u32.to_ne_bytes());

        assert_eq!(
            parse_registry_global_interface(&payload),
            Some("zwlr_data_control_manager_v1")
        );
    }
}
