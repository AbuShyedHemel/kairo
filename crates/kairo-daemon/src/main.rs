// SPDX-License-Identifier: GPL-3.0-or-later

mod clipboard_watcher;
mod dbus_api;
mod state;
mod tray;

use anyhow::Result;
use clap::Parser;
use clipboard_watcher::run_clipboard_watcher;
use dbus_api::KairoDbusService;
use ksni::TrayMethods;
use state::DaemonState;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tracing::info;
use tray::KairoTray;

#[derive(Parser)]
#[command(
    name = "kairo-daemon",
    version,
    about = "Kairo background telemetry and utility service"
)]
struct Args {}

fn detect_gnome_extension_enabled() -> bool {
    let Ok(out) = Command::new("gnome-extensions")
        .args(["info", "kairo@abushyedhemel.github.io"])
        .output()
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.contains("State: ACTIVE") || text.contains("Enabled: Yes")
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let _args = Args::parse();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "kairo_daemon=info".into()),
        )
        .init();

    let state = Arc::new(Mutex::new(DaemonState::load()?));
    let gnome_ext = detect_gnome_extension_enabled();

    let dbus_service = KairoDbusService {
        state: state.clone(),
    };
    let conn = zbus::connection::Builder::session()?
        .name("io.github.abushyedhemel.Kairo.Daemon")?
        .serve_at("/io/github/abushyedhemel/Kairo/Daemon", dbus_service)?
        .build()
        .await?;

    let (shutdown_tx, mut shutdown_rx) = tokio::sync::watch::channel(false);

    let tray_service = KairoTray::new(state.clone(), shutdown_tx.clone(), gnome_ext);
    let tray_handle = tray_service.assume_sni_available(true).spawn().await.ok();

    let watcher_state = state.clone();
    let watcher_conn = conn.clone();
    tokio::spawn(async move {
        run_clipboard_watcher(watcher_state, watcher_conn, gnome_ext).await;
    });

    info!("kairo-daemon started on D-Bus io.github.abushyedhemel.Kairo.Daemon");

    // Two quick baseline reads so CPU and Network rates are immediately accurate
    {
        let mut guard = state.lock().unwrap();
        let _ = guard.tick_sample();
    }
    tokio::time::sleep(Duration::from_millis(180)).await;
    {
        let mut guard = state.lock().unwrap();
        let _ = guard.tick_sample();
    }

    loop {
        let interval_ms = {
            let guard = state.lock().unwrap();
            if guard.config.any_monitor_enabled() || guard.keep_awake_cookie.is_some() {
                guard.config.top_bar.refresh_interval_ms
            } else {
                5000
            }
        };

        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(interval_ms)) => {}
            _ = tokio::signal::ctrl_c() => {
                info!("Received SIGINT/SIGTERM, shutting down kairo-daemon");
                break;
            }
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
            }
        }

        let (snap_json, summary, ka_active, mic_muted, clip_priv) = {
            let mut guard = state.lock().unwrap();
            let snap = guard.tick_sample();
            let json = serde_json::to_string(&snap).unwrap_or_else(|_| "{}".to_string());
            (
                json,
                snap.top_bar_summary,
                snap.keep_awake.active,
                snap.mic_muted.unwrap_or(false),
                snap.clipboard_private,
            )
        };

        if let Ok(iface) = conn
            .object_server()
            .interface::<_, KairoDbusService>("/io/github/abushyedhemel/Kairo/Daemon")
            .await
        {
            let _ = KairoDbusService::snapshot_updated(iface.signal_emitter(), &snap_json).await;
        }

        if let Some(ref handle) = tray_handle {
            let _ = handle
                .update(move |t| {
                    t.summary_label = summary;
                    t.keep_awake_active = ka_active;
                    t.mic_muted = mic_muted;
                    t.clipboard_private = clip_priv;
                })
                .await;
        }
    }

    {
        let mut guard = state.lock().unwrap();
        guard.stop_keep_awake();
        if guard.config.clipboard.clear_on_exit {
            let _ = guard.clipboard.clear(true);
        }
    }

    Ok(())
}
