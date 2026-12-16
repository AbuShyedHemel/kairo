// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::Result;
use kairo_core::ai_usage::AiUsageSummary;
use kairo_core::clipboard::ClipboardEntry;
use kairo_core::config::KairoConfig;
use kairo_core::metrics::{
    AudioState, CapabilityReport, CleanerTarget, ColorPickResult, DisplayMonitor, KeepAwakeStatus,
    ListeningPort, ProcessInfo, QuickToggleState, TelemetrySnapshot,
};
use kairo_core::scratchpad::ScratchpadNote;
use kairo_core::snippets::Snippet;
use serde::Deserialize;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;
use zbus::blocking::{Connection, Proxy};
use zbus::proxy::CacheProperties;

const BUS_NAME: &str = "io.github.abushyedhemel.Kairo.Daemon";
const OBJ_PATH: &str = "/io/github/abushyedhemel/Kairo/Daemon";
const IFACE_NAME: &str = "io.github.abushyedhemel.Kairo.Daemon";

#[derive(Debug, Clone, Deserialize)]
pub struct FeatureDto {
    pub id: String,
    pub group: String,
    pub title: String,
    pub summary: String,
    pub enabled: bool,
    pub top_bar_widget: bool,
}

#[derive(Clone)]
pub struct KairoClient {
    /// One long-lived proxy shared by every call. Building a proxy per call (the old
    /// behaviour) re-ran zbus' property-cache and signal-match setup on each request.
    proxy: Proxy<'static>,
}

impl KairoClient {
    pub fn connect_or_spawn() -> Result<Self> {
        let conn = Connection::session()?;
        let proxy = zbus::blocking::proxy::Builder::<Proxy<'static>>::new(&conn)
            .destination(BUS_NAME)?
            .path(OBJ_PATH)?
            .interface(IFACE_NAME)?
            .cache_properties(CacheProperties::No)
            .build()?;
        let client = Self { proxy };
        if client.ping().is_ok() {
            return Ok(client);
        }

        let daemon_exe = find_daemon_binary();
        let _ = Command::new(daemon_exe)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();

        for _ in 0..20 {
            thread::sleep(Duration::from_millis(80));
            if client.ping().is_ok() {
                return Ok(client);
            }
        }
        Ok(client)
    }

    fn proxy(&self) -> Result<&Proxy<'static>> {
        Ok(&self.proxy)
    }

    pub fn ping(&self) -> Result<String> {
        Ok(self.proxy()?.call("Ping", &())?)
    }

    pub fn snapshot(&self) -> Result<TelemetrySnapshot> {
        let raw: String = self.proxy()?.call("GetSnapshotJson", &())?;
        Ok(serde_json::from_str(&raw)?)
    }

    /// `None` while AI Usage is disabled or its first log scan is still running.
    pub fn ai_usage(&self) -> Result<Option<AiUsageSummary>> {
        let raw: String = self.proxy()?.call("GetAiUsageJson", &())?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn config(&self) -> Result<KairoConfig> {
        let raw: String = self.proxy()?.call("GetConfigJson", &())?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn save_config(&self, cfg: &KairoConfig) -> Result<bool> {
        let json = serde_json::to_string(cfg)?;
        Ok(self.proxy()?.call("SaveConfigJson", &(json,))?)
    }

    pub fn features(&self) -> Result<Vec<FeatureDto>> {
        let raw: String = self.proxy()?.call("GetFeaturesJson", &())?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn capabilities(&self) -> Result<Vec<CapabilityReport>> {
        let raw: String = self.proxy()?.call("GetCapabilitiesJson", &())?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn set_feature_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        let _: String = self.proxy()?.call("SetFeatureEnabled", &(id, enabled))?;
        Ok(())
    }

    pub fn apply_preset(&self, preset_id: &str) -> Result<()> {
        let _: String = self.proxy()?.call("ApplyPreset", &(preset_id,))?;
        Ok(())
    }

    pub fn clipboard_history(
        &self,
        query: &str,
        regex: bool,
        limit: u32,
    ) -> Result<Vec<ClipboardEntry>> {
        let raw: String = self
            .proxy()?
            .call("GetClipboardHistory", &(query, regex, limit))?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn select_clipboard(&self, id: i64, plain: bool) -> Result<bool> {
        Ok(self.proxy()?.call("SelectClipboardItem", &(id, plain))?)
    }

    pub fn toggle_pin_clipboard(&self, id: i64) -> Result<bool> {
        Ok(self.proxy()?.call("TogglePinClipboard", &(id,))?)
    }

    pub fn delete_clipboard(&self, id: i64) -> Result<bool> {
        Ok(self.proxy()?.call("DeleteClipboardItem", &(id,))?)
    }

    pub fn clear_clipboard(&self, keep_pinned: bool) -> Result<u32> {
        Ok(self.proxy()?.call("ClearClipboard", &(keep_pinned,))?)
    }

    pub fn set_clipboard_private(&self, private_mode: bool) -> Result<bool> {
        Ok(self
            .proxy()?
            .call("SetClipboardPrivate", &(private_mode,))?)
    }

    pub fn push_clipboard_text(&self, text: &str) -> Result<bool> {
        Ok(self.proxy()?.call("PushClipboardText", &(text, ""))?)
    }

    pub fn audio_state(&self) -> Result<AudioState> {
        let raw: String = self.proxy()?.call("GetAudioJson", &())?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn set_audio_volume(&self, node_id: u32, volume: f64) -> Result<bool> {
        Ok(self.proxy()?.call("SetAudioVolume", &(node_id, volume))?)
    }

    pub fn set_audio_mute(&self, node_id: u32, muted: bool) -> Result<bool> {
        Ok(self.proxy()?.call("SetAudioMute", &(node_id, muted))?)
    }

    pub fn set_default_sink(&self, node_id: u32) -> Result<bool> {
        Ok(self.proxy()?.call("SetDefaultSink", &(node_id,))?)
    }

    pub fn set_default_source(&self, node_id: u32) -> Result<bool> {
        Ok(self.proxy()?.call("SetDefaultSource", &(node_id,))?)
    }

    pub fn toggle_mic_mute(&self) -> Result<bool> {
        Ok(self.proxy()?.call("ToggleMicMute", &())?)
    }

    pub fn toggle_keep_awake(&self, minutes: u32) -> Result<KeepAwakeStatus> {
        let raw: String = self.proxy()?.call("ToggleKeepAwake", &(minutes,))?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn displays(&self, include_ddc: bool) -> Result<Vec<DisplayMonitor>> {
        let raw: String = self.proxy()?.call("GetDisplaysJson", &(include_ddc,))?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn set_brightness(&self, monitor_id: &str, pct: u32) -> Result<bool> {
        Ok(self
            .proxy()?
            .call("SetDisplayBrightness", &(monitor_id, pct))?)
    }

    pub fn quick_toggle_state(&self) -> Result<QuickToggleState> {
        let raw: String = self.proxy()?.call("GetQuickToggleStateJson", &())?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn run_quick_toggle(&self, action: &str) -> Result<bool> {
        Ok(self.proxy()?.call("RunQuickToggle", &(action,))?)
    }

    pub fn processes(&self, limit: u32) -> Result<Vec<ProcessInfo>> {
        let raw: String = self.proxy()?.call("GetProcessesJson", &(limit,))?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn kill_process(&self, pid: i32, force: bool) -> Result<bool> {
        Ok(self.proxy()?.call("KillProcess", &(pid, force))?)
    }

    pub fn ports(&self) -> Result<Vec<ListeningPort>> {
        let raw: String = self.proxy()?.call("GetListeningPortsJson", &())?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn snippets(&self, query: &str) -> Result<Vec<Snippet>> {
        let raw: String = self.proxy()?.call("GetSnippetsJson", &(query,))?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn upsert_snippet(&self, snippet: &Snippet) -> Result<bool> {
        let json = serde_json::to_string(snippet)?;
        Ok(self.proxy()?.call("UpsertSnippetJson", &(json,))?)
    }

    pub fn delete_snippet(&self, id: &str) -> Result<bool> {
        Ok(self.proxy()?.call("DeleteSnippet", &(id,))?)
    }

    pub fn copy_snippet(&self, id: &str) -> Result<String> {
        Ok(self.proxy()?.call("CopySnippet", &(id,))?)
    }

    pub fn scratchpad_notes(&self) -> Result<Vec<ScratchpadNote>> {
        let raw: String = self.proxy()?.call("GetScratchpadJson", &())?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn save_scratchpad(&self, note: &ScratchpadNote) -> Result<bool> {
        let json = serde_json::to_string(note)?;
        Ok(self.proxy()?.call("SaveScratchpadJson", &(json,))?)
    }

    pub fn delete_scratchpad(&self, id: &str) -> Result<bool> {
        Ok(self.proxy()?.call("DeleteScratchpad", &(id,))?)
    }

    pub fn pick_color(&self) -> Result<Option<ColorPickResult>> {
        let raw: String = self.proxy()?.call("PickColorJson", &())?;
        if raw == "{}" || raw.is_empty() {
            Ok(None)
        } else {
            Ok(Some(serde_json::from_str(&raw)?))
        }
    }

    pub fn take_screenshot(&self) -> Result<String> {
        Ok(self.proxy()?.call("TakeScreenshot", &())?)
    }

    pub fn scan_cleaner(&self) -> Result<Vec<CleanerTarget>> {
        let raw: String = self.proxy()?.call("ScanCleanerJson", &())?;
        Ok(serde_json::from_str(&raw)?)
    }

    pub fn clean_target(&self, id: &str) -> Result<u64> {
        Ok(self.proxy()?.call("CleanTarget", &(id,))?)
    }
}

fn find_daemon_binary() -> String {
    if let Ok(cur) = std::env::current_exe()
        && let Some(dir) = cur.parent()
    {
        let sibling = dir.join("kairo-daemon");
        if sibling.exists() {
            return sibling.to_string_lossy().into_owned();
        }
    }
    "kairo-daemon".to_string()
}
