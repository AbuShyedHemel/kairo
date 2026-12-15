// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::{Context, Result, bail};
use kairo_core::metrics::{AudioDevice, AudioState, AudioStream};
use kairo_platform::AudioBackend;
use serde_json::Value;
use std::process::Command;

pub struct LinuxAudioBackend;

impl Default for LinuxAudioBackend {
    fn default() -> Self {
        Self
    }
}

impl LinuxAudioBackend {
    pub fn new() -> Self {
        Self
    }

    fn wpctl_volume_and_mute(id_or_alias: &str) -> (f32, bool) {
        let Ok(out) = Command::new("wpctl")
            .args(["get-volume", id_or_alias])
            .output()
        else {
            return (1.0, false);
        };
        if !out.status.success() {
            return (1.0, false);
        }
        let s = String::from_utf8_lossy(&out.stdout);
        parse_wpctl_get_volume(&s)
    }

    fn wpctl_default_id(alias: &str) -> Option<u32> {
        let out = Command::new("wpctl")
            .args(["inspect", alias])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let s = String::from_utf8_lossy(&out.stdout);
        // First line looks like: "id 57, type PipeWire:Interface:Node"
        let first = s.lines().next()?;
        first
            .strip_prefix("id ")
            .and_then(|r| r.split(',').next())
            .and_then(|num| num.trim().parse::<u32>().ok())
    }
}

impl AudioBackend for LinuxAudioBackend {
    fn query_state(&self) -> Result<AudioState> {
        let out = Command::new("pw-dump")
            .output()
            .context("Failed to execute pw-dump")?;
        if !out.status.success() {
            bail!("pw-dump failed");
        }
        let nodes: Vec<Value> = serde_json::from_slice(&out.stdout)?;
        let default_sink = Self::wpctl_default_id("@DEFAULT_AUDIO_SINK@");
        let default_source = Self::wpctl_default_id("@DEFAULT_AUDIO_SOURCE@");

        let mut state = parse_pw_dump_nodes(&nodes, default_sink, default_source);

        for sink in &mut state.sinks {
            let (vol, muted) = Self::wpctl_volume_and_mute(&sink.id.to_string());
            sink.volume = vol;
            sink.muted = muted;
        }
        for src in &mut state.sources {
            let (vol, muted) = Self::wpctl_volume_and_mute(&src.id.to_string());
            src.volume = vol;
            src.muted = muted;
        }
        for stream in &mut state.streams {
            let (vol, muted) = Self::wpctl_volume_and_mute(&stream.id.to_string());
            stream.volume = vol;
            stream.muted = muted;
        }
        state.mic_muted = !state.sources.is_empty() && state.sources.iter().all(|s| s.muted);
        Ok(state)
    }

    fn set_node_volume(&self, node_id: u32, volume: f32) -> Result<()> {
        let clamped = volume.clamp(0.0, 1.5);
        let status = Command::new("wpctl")
            .args([
                "set-volume",
                &node_id.to_string(),
                &format!("{clamped:.2}"),
                "-l",
                "1.5",
            ])
            .status()?;
        if !status.success() {
            bail!("wpctl set-volume failed");
        }
        Ok(())
    }

    fn set_node_mute(&self, node_id: u32, muted: bool) -> Result<()> {
        let status = Command::new("wpctl")
            .args([
                "set-mute",
                &node_id.to_string(),
                if muted { "1" } else { "0" },
            ])
            .status()?;
        if !status.success() {
            bail!("wpctl set-mute failed");
        }
        Ok(())
    }

    fn set_default_sink(&self, node_id: u32) -> Result<()> {
        let status = Command::new("wpctl")
            .args(["set-default", &node_id.to_string()])
            .status()?;
        if !status.success() {
            bail!("wpctl set-default sink failed");
        }
        Ok(())
    }

    fn set_default_source(&self, node_id: u32) -> Result<()> {
        let status = Command::new("wpctl")
            .args(["set-default", &node_id.to_string()])
            .status()?;
        if !status.success() {
            bail!("wpctl set-default source failed");
        }
        Ok(())
    }

    fn toggle_mic_mute(&self) -> Result<bool> {
        let state = self.query_state()?;
        let target_muted = !state.mic_muted;
        if state.sources.is_empty() {
            let _ = Command::new("wpctl")
                .args([
                    "set-mute",
                    "@DEFAULT_AUDIO_SOURCE@",
                    if target_muted { "1" } else { "0" },
                ])
                .status();
            return Ok(target_muted);
        }
        for src in &state.sources {
            let _ = self.set_node_mute(src.id, target_muted);
        }
        Ok(target_muted)
    }
}

pub fn parse_wpctl_get_volume(raw: &str) -> (f32, bool) {
    let muted = raw.contains("[MUTED]");
    let vol = raw
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(1.0);
    (vol, muted)
}

pub fn parse_pw_dump_nodes(
    nodes: &[Value],
    default_sink: Option<u32>,
    default_source: Option<u32>,
) -> AudioState {
    let mut sinks = Vec::new();
    let mut sources = Vec::new();
    let mut streams = Vec::new();

    for obj in nodes {
        if obj.get("type").and_then(Value::as_str) != Some("PipeWire:Interface:Node") {
            continue;
        }
        let Some(id) = obj.get("id").and_then(Value::as_u64).map(|v| v as u32) else {
            continue;
        };
        let Some(props) = obj.pointer("/info/props") else {
            continue;
        };
        let media_class = props
            .get("media.class")
            .and_then(Value::as_str)
            .unwrap_or("");
        let name = props
            .get("node.name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let desc = props
            .get("node.description")
            .or_else(|| props.get("node.nick"))
            .or_else(|| props.get("application.name"))
            .and_then(Value::as_str)
            .unwrap_or(&name)
            .to_string();

        match media_class {
            "Audio/Sink" => sinks.push(AudioDevice {
                id,
                name,
                description: desc,
                volume: 1.0,
                muted: false,
                is_default: default_sink == Some(id),
            }),
            "Audio/Source" => sources.push(AudioDevice {
                id,
                name,
                description: desc,
                volume: 1.0,
                muted: false,
                is_default: default_source == Some(id),
            }),
            "Stream/Output/Audio" => {
                let app_name = props
                    .get("application.name")
                    .and_then(Value::as_str)
                    .unwrap_or(&desc)
                    .to_string();
                let media_name = props
                    .get("media.name")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                streams.push(AudioStream {
                    id,
                    app_name,
                    media_name,
                    volume: 1.0,
                    muted: false,
                });
            }
            _ => {}
        }
    }

    AudioState {
        sinks,
        sources,
        streams,
        mic_muted: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wpctl_volume_and_pw_dump() {
        assert_eq!(parse_wpctl_get_volume("Volume: 0.40\n"), (0.40, false));
        assert_eq!(
            parse_wpctl_get_volume("Volume: 1.25 [MUTED]\n"),
            (1.25, true)
        );

        let sample: Vec<Value> = serde_json::from_str(
            r#"[
              {"id":57,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Audio/Sink","node.name":"alsa_output","node.description":"Built-in Audio"}}},
              {"id":103,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Stream/Output/Audio","application.name":"Google Chrome","media.name":"Playback"}}}
            ]"#,
        )
        .unwrap();
        let st = parse_pw_dump_nodes(&sample, Some(57), None);
        assert_eq!(st.sinks.len(), 1);
        assert!(st.sinks[0].is_default);
        assert_eq!(st.streams.len(), 1);
        assert_eq!(st.streams[0].app_name, "Google Chrome");
    }
}
