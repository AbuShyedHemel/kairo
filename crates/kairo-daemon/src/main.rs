// SPDX-License-Identifier: GPL-3.0-or-later

mod ai_usage_worker;
mod clipboard_watcher;
mod dbus_api;
mod state;
mod tray;
mod tray_icons;

use anyhow::Result;
use clap::Parser;
use clipboard_watcher::run_clipboard_watcher;
use dbus_api::KairoDbusService;
use state::DaemonState;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tracing::info;
use tray::TrayCluster;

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

    let tray_notify = Arc::new(tokio::sync::Notify::new());
    let (shutdown_tx, mut shutdown_rx) = tokio::sync::watch::channel(false);
    let dbus_service = KairoDbusService {
        state: state.clone(),
        tray_notify: tray_notify.clone(),
        shutdown_tx: shutdown_tx.clone(),
    };
    let conn = zbus::connection::Builder::session()?
        .serve_at("/io/github/abushyedhemel/Kairo/Daemon", dbus_service)?
        .build()
        .await?;
    // One daemon per session. Both the login autostart entry and the systemd
    // unit may launch us; the default name flags would let a second copy take
    // the name over while the first keeps running, so ask without replacing
    // anyone and step aside if another Kairo already owns it.
    let reply = conn
        .request_name_with_flags(
            "io.github.abushyedhemel.Kairo.Daemon",
            zbus::fdo::RequestNameFlags::DoNotQueue.into(),
        )
        .await?;
    if !matches!(
        reply,
        zbus::fdo::RequestNameReply::PrimaryOwner | zbus::fdo::RequestNameReply::AlreadyOwner
    ) {
        tracing::info!("another kairo-daemon is already running; exiting");
        return Ok(());
    }

    // Perform two quick baseline reads before registering trays so every
    // top-bar indicator immediately renders its real-time status (no "..." / 0%).
    {
        let mut guard = state.lock().unwrap();
        let _ = guard.tick_sample();
    }
    tokio::time::sleep(Duration::from_millis(180)).await;
    {
        let mut guard = state.lock().unwrap();
        let _ = guard.tick_sample();
    }

    let mut tray_cluster = TrayCluster::spawn_all(
        state.clone(),
        shutdown_tx.clone(),
        tray_notify.clone(),
        gnome_ext,
    )
    .await;

    let watcher_state = state.clone();
    let watcher_conn = conn.clone();
    tokio::spawn(async move {
        run_clipboard_watcher(watcher_state, watcher_conn, gnome_ext).await;
    });

    info!("kairo-daemon started on D-Bus io.github.abushyedhemel.Kairo.Daemon");

    loop {
        let interval_ms = {
            let guard = state.lock().unwrap();
            if guard.config.any_monitor_enabled() || guard.keep_awake_cookie.is_some() {
                guard.config.top_bar.refresh_interval_ms
            } else {
                5000
            }
        };

        let mut only_tray_refresh = false;
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(interval_ms)) => {}
            _ = tray_notify.notified() => {
                only_tray_refresh = true;
            }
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

        let (cfg, snap, snap_json) = {
            let mut guard = state.lock().unwrap();
            let snap = if only_tray_refresh {
                guard.snapshot.clone()
            } else {
                guard.tick_sample()
            };
            let json = serde_json::to_string(&snap).unwrap_or_else(|_| "{}".to_string());
            (guard.config.clone(), snap, json)
        };

        if !only_tray_refresh
            && let Ok(iface) = conn
                .object_server()
                .interface::<_, KairoDbusService>("/io/github/abushyedhemel/Kairo/Daemon")
                .await
        {
            let _ = KairoDbusService::snapshot_updated(iface.signal_emitter(), &snap_json).await;
        }

        tray_cluster
            .sync(state.clone(), shutdown_tx.clone(), &cfg, &snap, &[])
            .await;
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
