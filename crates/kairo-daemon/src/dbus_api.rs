// SPDX-License-Identifier: GPL-3.0-or-later

use crate::state::DaemonState;
use kairo_core::config::KairoConfig;
use kairo_core::features::FEATURE_CATALOG;
use kairo_core::scratchpad::ScratchpadNote;
use kairo_core::snippets::Snippet;
use kairo_platform::{AudioBackend, DisplayBackend, PowerAndToolsBackend, ProcessBackend};
use serde::Serialize;
use std::process::Command;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;
use zbus::interface;
use zbus::object_server::SignalEmitter;

#[derive(Serialize)]
struct FeatureDto {
    id: &'static str,
    group: String,
    group_title: &'static str,
    title: &'static str,
    summary: &'static str,
    enabled: bool,
    top_bar_widget: bool,
}

pub struct KairoDbusService {
    pub state: Arc<Mutex<DaemonState>>,
    pub tray_notify: Arc<Notify>,
    /// Stops the daemon cleanly (the same path as the tray's Quit item).
    pub shutdown_tx: tokio::sync::watch::Sender<bool>,
}

#[interface(name = "io.github.abushyedhemel.Kairo.Daemon")]
impl KairoDbusService {
    fn ping(&self) -> String {
        "pong".to_string()
    }

    fn get_snapshot_json(&self) -> String {
        let guard = self.state.lock().unwrap();
        serde_json::to_string(&guard.snapshot).unwrap_or_else(|_| "{}".to_string())
    }

    /// Full AI usage summary, or `null` while the feature is off or the first scan runs.
    fn get_ai_usage_json(&self) -> String {
        let summary = {
            let guard = self.state.lock().unwrap();
            if !guard
                .config
                .is_enabled(kairo_core::features::KairoFeature::AiUsage)
            {
                return "null".to_string();
            }
            guard.ai_usage.latest_and_refresh()
        };
        match summary {
            Some(s) => serde_json::to_string(&*s).unwrap_or_else(|_| "null".to_string()),
            None => "null".to_string(),
        }
    }

    fn get_config_json(&self) -> String {
        let guard = self.state.lock().unwrap();
        serde_json::to_string(&guard.config).unwrap_or_else(|_| "{}".to_string())
    }

    fn get_features_json(&self) -> String {
        let guard = self.state.lock().unwrap();
        let list: Vec<FeatureDto> = FEATURE_CATALOG
            .iter()
            .map(|d| FeatureDto {
                id: d.id,
                group: format!("{:?}", d.group),
                group_title: d.group.title(),
                title: d.title,
                summary: d.summary,
                enabled: guard.config.is_enabled(d.feature),
                top_bar_widget: d.top_bar_widget,
            })
            .collect();
        serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
    }

    fn get_capabilities_json(&self) -> String {
        let guard = self.state.lock().unwrap();
        let caps = guard.capabilities();
        serde_json::to_string(&caps).unwrap_or_else(|_| "[]".to_string())
    }

    async fn set_feature_enabled(
        &self,
        #[zbus(signal_emitter)] ctxt: SignalEmitter<'_>,
        id: &str,
        enabled: bool,
    ) -> String {
        let snap_json = {
            let mut guard = self.state.lock().unwrap();
            let _ = guard.set_feature_enabled(id, enabled);
            let snap = guard.tick_sample();
            serde_json::to_string(&snap).unwrap_or_else(|_| "{}".to_string())
        };
        let _ = Self::features_changed(&ctxt).await;
        let _ = Self::snapshot_updated(&ctxt, &snap_json).await;
        self.tray_notify.notify_one();
        snap_json
    }

    async fn apply_preset(
        &self,
        #[zbus(signal_emitter)] ctxt: SignalEmitter<'_>,
        preset_id: &str,
    ) -> String {
        let snap_json = {
            let mut guard = self.state.lock().unwrap();
            let _ = guard.apply_preset(preset_id);
            let snap = guard.tick_sample();
            serde_json::to_string(&snap).unwrap_or_else(|_| "{}".to_string())
        };
        let _ = Self::features_changed(&ctxt).await;
        let _ = Self::snapshot_updated(&ctxt, &snap_json).await;
        self.tray_notify.notify_one();
        snap_json
    }

    async fn save_config_json(
        &self,
        #[zbus(signal_emitter)] ctxt: SignalEmitter<'_>,
        json: &str,
    ) -> bool {
        let Ok(mut new_cfg) = serde_json::from_str::<KairoConfig>(json) else {
            return false;
        };
        new_cfg.normalize();
        let snap_json = {
            let mut guard = self.state.lock().unwrap();
            guard.config = new_cfg;
            if guard.config.save_atomic(&guard.config_path).is_err() {
                return false;
            }
            let snap = guard.tick_sample();
            serde_json::to_string(&snap).unwrap_or_else(|_| "{}".to_string())
        };
        let _ = Self::features_changed(&ctxt).await;
        let _ = Self::snapshot_updated(&ctxt, &snap_json).await;
        self.tray_notify.notify_one();
        true
    }

    fn get_clipboard_history(&self, query: &str, regex: bool, limit: u32) -> String {
        let guard = self.state.lock().unwrap();
        let items = guard
            .clipboard
            .query(query, regex, limit.clamp(1, 500) as usize)
            .unwrap_or_default();
        serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string())
    }

    async fn push_clipboard_text(
        &self,
        #[zbus(signal_emitter)] ctxt: SignalEmitter<'_>,
        text: &str,
        source_app: &str,
    ) -> bool {
        let (changed, count) = {
            let mut guard = self.state.lock().unwrap();
            guard.extension_clipboard_active = true;
            let ok = guard.push_clipboard_text(text, source_app).unwrap_or(false);
            (ok, guard.snapshot.clipboard_count as u32)
        };
        if changed {
            let _ = Self::clipboard_changed(&ctxt, count).await;
            self.tray_notify.notify_one();
        }
        changed
    }

    fn select_clipboard_item(&self, id: i64, plain: bool) -> bool {
        let mut guard = self.state.lock().unwrap();
        guard.select_clipboard_item(id, plain).unwrap_or(false)
    }

    fn toggle_pin_clipboard(&self, id: i64) -> bool {
        let guard = self.state.lock().unwrap();
        guard.clipboard.toggle_pin(id).unwrap_or(false)
    }

    async fn delete_clipboard_item(
        &self,
        #[zbus(signal_emitter)] ctxt: SignalEmitter<'_>,
        id: i64,
    ) -> bool {
        let (ok, count) = {
            let mut guard = self.state.lock().unwrap();
            let res = guard.clipboard.delete(id).is_ok();
            guard.snapshot.clipboard_count = guard.clipboard.count().unwrap_or(0);
            (res, guard.snapshot.clipboard_count as u32)
        };
        let _ = Self::clipboard_changed(&ctxt, count).await;
        self.tray_notify.notify_one();
        ok
    }

    async fn clear_clipboard(
        &self,
        #[zbus(signal_emitter)] ctxt: SignalEmitter<'_>,
        keep_pinned: bool,
    ) -> u32 {
        let (deleted, count) = {
            let mut guard = self.state.lock().unwrap();
            let del = guard.clipboard.clear(keep_pinned).unwrap_or(0) as u32;
            guard.snapshot.clipboard_count = guard.clipboard.count().unwrap_or(0);
            (del, guard.snapshot.clipboard_count as u32)
        };
        let _ = Self::clipboard_changed(&ctxt, count).await;
        self.tray_notify.notify_one();
        deleted
    }

    async fn set_clipboard_private(
        &self,
        #[zbus(signal_emitter)] ctxt: SignalEmitter<'_>,
        private_mode: bool,
    ) -> bool {
        let snap_json = {
            let mut guard = self.state.lock().unwrap();
            guard.config.clipboard.private_mode = private_mode;
            guard.snapshot.clipboard_private = private_mode;
            let _ = guard.config.save_atomic(&guard.config_path);
            serde_json::to_string(&guard.snapshot).unwrap_or_else(|_| "{}".to_string())
        };
        let _ = Self::snapshot_updated(&ctxt, &snap_json).await;
        self.tray_notify.notify_one();
        true
    }

    fn get_audio_json(&self) -> String {
        let guard = self.state.lock().unwrap();
        let st = guard.query_audio().unwrap_or_default();
        serde_json::to_string(&st).unwrap_or_else(|_| "{}".to_string())
    }

    fn set_audio_volume(&self, node_id: u32, volume: f64) -> bool {
        let mut guard = self.state.lock().unwrap();
        let ok = guard.audio.set_node_volume(node_id, volume as f32).is_ok();
        if ok {
            guard.last_mic_probe = std::time::Instant::now() - std::time::Duration::from_secs(60);
        }
        ok
    }

    fn set_audio_mute(&self, node_id: u32, muted: bool) -> bool {
        let mut guard = self.state.lock().unwrap();
        let ok = guard.audio.set_node_mute(node_id, muted).is_ok();
        if ok {
            guard.last_mic_probe = std::time::Instant::now() - std::time::Duration::from_secs(60);
        }
        ok
    }

    fn set_default_sink(&self, node_id: u32) -> bool {
        let guard = self.state.lock().unwrap();
        guard.audio.set_default_sink(node_id).is_ok()
    }

    fn set_default_source(&self, node_id: u32) -> bool {
        let guard = self.state.lock().unwrap();
        guard.audio.set_default_source(node_id).is_ok()
    }

    /// Quits the daemon. A clean exit, so systemd does not restart it; it starts
    /// again at the next login or when the Kairo app is opened.
    async fn quit(&self) -> bool {
        tracing::info!("Quit requested over D-Bus");
        self.shutdown_tx.send(true).is_ok()
    }

    async fn toggle_mic_mute(&self, #[zbus(signal_emitter)] ctxt: SignalEmitter<'_>) -> bool {
        let (muted, snap_json) = {
            let mut guard = self.state.lock().unwrap();
            let m = guard.audio.toggle_mic_mute().unwrap_or(false);
            guard.cached_mic_muted = Some(m);
            guard.snapshot.mic_muted = Some(m);
            let s = serde_json::to_string(&guard.snapshot).unwrap_or_else(|_| "{}".to_string());
            (m, s)
        };
        let _ = Self::snapshot_updated(&ctxt, &snap_json).await;
        self.tray_notify.notify_one();
        muted
    }

    async fn toggle_keep_awake(
        &self,
        #[zbus(signal_emitter)] ctxt: SignalEmitter<'_>,
        minutes: u32,
    ) -> String {
        let (ka_json, snap_json) = {
            let mut guard = self.state.lock().unwrap();
            let status = guard.toggle_keep_awake(minutes);
            let ka = serde_json::to_string(&status).unwrap_or_else(|_| "{}".to_string());
            let s = serde_json::to_string(&guard.snapshot).unwrap_or_else(|_| "{}".to_string());
            (ka, s)
        };
        let _ = Self::snapshot_updated(&ctxt, &snap_json).await;
        self.tray_notify.notify_one();
        ka_json
    }

    fn get_displays_json(&self, include_ddc: bool) -> String {
        let guard = self.state.lock().unwrap();
        let list = guard.query_displays(include_ddc).unwrap_or_default();
        serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
    }

    fn set_display_brightness(&self, monitor_id: &str, pct: u32) -> bool {
        let mut guard = self.state.lock().unwrap();
        let ok = guard.display.set_brightness(monitor_id, pct).is_ok();
        if ok {
            guard.cached_brightness_pct = Some(pct.min(100));
            guard.snapshot.brightness_pct = guard.cached_brightness_pct;
            self.tray_notify.notify_one();
        }
        ok
    }

    fn get_quick_toggle_state_json(&self) -> String {
        let guard = self.state.lock().unwrap();
        let st = guard.query_quick_toggles().unwrap_or_default();
        serde_json::to_string(&st).unwrap_or_else(|_| "{}".to_string())
    }

    fn run_quick_toggle(&self, action: &str) -> bool {
        let guard = self.state.lock().unwrap();
        guard.tools.run_quick_toggle(action).is_ok()
    }

    fn get_processes_json(&self, limit: u32) -> String {
        let guard = self.state.lock().unwrap();
        let list = guard
            .query_processes(limit.clamp(5, 100) as usize)
            .unwrap_or_default();
        serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
    }

    fn kill_process(&self, pid: i32, force: bool) -> bool {
        let guard = self.state.lock().unwrap();
        guard.processes.kill_process(pid, force).is_ok()
    }

    fn get_listening_ports_json(&self) -> String {
        let guard = self.state.lock().unwrap();
        let list = guard.query_ports().unwrap_or_default();
        serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
    }

    fn get_snippets_json(&self, query: &str) -> String {
        let guard = self.state.lock().unwrap();
        let list = guard.snippets.search(query);
        serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
    }

    fn upsert_snippet_json(&self, json: &str) -> bool {
        let Ok(snip) = serde_json::from_str::<Snippet>(json) else {
            return false;
        };
        let mut guard = self.state.lock().unwrap();
        guard.upsert_snippet(snip).is_ok()
    }

    fn delete_snippet(&self, id: &str) -> bool {
        let mut guard = self.state.lock().unwrap();
        guard.delete_snippet(id).unwrap_or(false)
    }

    fn copy_snippet(&self, id: &str) -> String {
        let mut guard = self.state.lock().unwrap();
        guard.copy_snippet(id).unwrap_or_default()
    }

    fn get_scratchpad_json(&self) -> String {
        let guard = self.state.lock().unwrap();
        let list = guard.list_scratchpad().unwrap_or_default();
        serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
    }

    fn save_scratchpad_json(&self, json: &str) -> bool {
        let Ok(note) = serde_json::from_str::<ScratchpadNote>(json) else {
            return false;
        };
        let guard = self.state.lock().unwrap();
        guard.save_scratchpad(&note).is_ok()
    }

    fn delete_scratchpad(&self, id: &str) -> bool {
        let guard = self.state.lock().unwrap();
        guard.delete_scratchpad(id).is_ok()
    }

    fn pick_color_json(&self) -> String {
        let mut guard = self.state.lock().unwrap();
        match guard.pick_color() {
            Ok(c) => serde_json::to_string(&c).unwrap_or_else(|_| "{}".to_string()),
            Err(_) => "{}".to_string(),
        }
    }

    fn take_screenshot(&self) -> String {
        let guard = self.state.lock().unwrap();
        guard.take_screenshot().ok().flatten().unwrap_or_default()
    }

    fn scan_cleaner_json(&self) -> String {
        let guard = self.state.lock().unwrap();
        let list = guard.scan_cleaner().unwrap_or_default();
        serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
    }

    fn clean_target(&self, target_id: &str) -> u64 {
        let guard = self.state.lock().unwrap();
        guard.clean_target(target_id).unwrap_or(0)
    }

    fn open_panel(&self, tab: &str) -> bool {
        spawn_ui_process(tab)
    }

    #[zbus(signal)]
    pub async fn snapshot_updated(ctxt: &SignalEmitter<'_>, json: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    pub async fn features_changed(ctxt: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    pub async fn clipboard_changed(ctxt: &SignalEmitter<'_>, count: u32) -> zbus::Result<()>;
}

pub fn spawn_ui_process(tab: &str) -> bool {
    let exe = find_ui_binary();
    let arg = if tab == "settings" {
        "--settings".to_string()
    } else if tab.is_empty() {
        "--panel=system".to_string()
    } else {
        format!("--panel={tab}")
    };
    match Command::new(exe)
        .arg(arg)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(child) => {
            crate::state::reap_in_background(child);
            true
        }
        Err(_) => false,
    }
}

fn find_ui_binary() -> String {
    if let Ok(cur) = std::env::current_exe()
        && let Some(dir) = cur.parent()
    {
        let sibling = dir.join("kairo");
        if sibling.exists() {
            return sibling.to_string_lossy().into_owned();
        }
    }
    "kairo".to_string()
}
