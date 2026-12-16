// SPDX-License-Identifier: GPL-3.0-or-later

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Every modular feature toggleable inside Kairo's Features Hub.
/// Variant serde names are stable identifiers persisted in config.toml.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KairoFeature {
    // System Monitor
    MonitorCpu,
    MonitorMemory,
    MonitorTemperature,
    MonitorNetwork,
    MonitorDisk,
    MonitorPower,
    MonitorProcesses,
    PortManager,
    SystemAlerts,

    // Clipboard & Links
    ClipboardHistory,
    UrlCleaner,
    AutoClearClipboard,
    PlainTextPaste,

    // Sound & Microphone
    SoundMixer,
    OutputSwitcher,
    MicMute,

    // Energy & Display
    KeepAwake,
    DisplayBrightness,
    ExternalDdcBrightness,
    QuickToggles,

    // Everyday Tools
    TextSnippets,
    Scratchpad,
    ColorPicker,
    ScreenshotCapture,
    SystemCleaner,

    // AI Tools
    AiUsage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FeatureGroup {
    Monitor,
    ClipboardFiles,
    Sound,
    EnergyDisplay,
    Tools,
    Ai,
}

impl FeatureGroup {
    pub const fn all() -> &'static [FeatureGroup] {
        &[
            FeatureGroup::Monitor,
            FeatureGroup::ClipboardFiles,
            FeatureGroup::Sound,
            FeatureGroup::EnergyDisplay,
            FeatureGroup::Tools,
            FeatureGroup::Ai,
        ]
    }

    pub const fn title(&self) -> &'static str {
        match self {
            FeatureGroup::Monitor => "System Monitor",
            FeatureGroup::ClipboardFiles => "Clipboard & Links",
            FeatureGroup::Sound => "Sound & Microphone",
            FeatureGroup::EnergyDisplay => "Energy & Display",
            FeatureGroup::Tools => "Everyday Tools",
            FeatureGroup::Ai => "AI Usage",
        }
    }

    pub const fn subtitle(&self) -> &'static str {
        match self {
            FeatureGroup::Monitor => {
                "CPU, memory, hardware thermals, network speed, disk, power, processes, and ports."
            }
            FeatureGroup::ClipboardFiles => {
                "Local SQLite clipboard history, plain-text copy, privacy controls, and tracking URL cleaner."
            }
            FeatureGroup::Sound => {
                "PipeWire per-app volume mixer (up to 150% boost), device switching, and global mic mute."
            }
            FeatureGroup::EnergyDisplay => {
                "Keep Awake inhibit timers, internal/DDC display brightness, and desktop quick toggles."
            }
            FeatureGroup::Tools => {
                "Text snippets, Markdown scratchpad, color picker, screenshot launcher, and system cleaner."
            }
            FeatureGroup::Ai => {
                "Token and estimated cost tracking for AI coding tools, read from local logs only."
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SystemCapability {
    ProcfsRead,
    SysfsSensors,
    ClipboardAccess,
    PipeWireControl,
    PortalInhibit,
    LogindBacklight,
    DdcutilI2c,
    PortalScreenshot,
    DesktopSettings,
    UserCacheWrite,
    AiToolLogs,
}

impl SystemCapability {
    pub const fn all() -> &'static [SystemCapability] {
        &[
            SystemCapability::ProcfsRead,
            SystemCapability::SysfsSensors,
            SystemCapability::ClipboardAccess,
            SystemCapability::PipeWireControl,
            SystemCapability::PortalInhibit,
            SystemCapability::LogindBacklight,
            SystemCapability::DdcutilI2c,
            SystemCapability::PortalScreenshot,
            SystemCapability::DesktopSettings,
            SystemCapability::UserCacheWrite,
            SystemCapability::AiToolLogs,
        ]
    }

    pub const fn title(&self) -> &'static str {
        match self {
            SystemCapability::ProcfsRead => "Kernel Telemetry (/proc & statvfs)",
            SystemCapability::SysfsSensors => "Hardware Sensors (/sys/class/hwmon & power)",
            SystemCapability::ClipboardAccess => "Clipboard Access (Wayland/X11)",
            SystemCapability::PipeWireControl => "PipeWire & WirePlumber Control",
            SystemCapability::PortalInhibit => "XDG Portal Idle/Suspend Inhibit",
            SystemCapability::LogindBacklight => "systemd-logind Backlight Control",
            SystemCapability::DdcutilI2c => "External Monitor DDC/CI (ddcutil)",
            SystemCapability::PortalScreenshot => "XDG Portal Screenshot & PickColor",
            SystemCapability::DesktopSettings => "Desktop Theme & Power Toggles",
            SystemCapability::UserCacheWrite => "User Local Data & Cache Cleanup",
            SystemCapability::AiToolLogs => "AI Coding Tool Logs (read-only)",
        }
    }

    pub const fn description(&self) -> &'static str {
        match self {
            SystemCapability::ProcfsRead => {
                "Reads /proc/stat, /proc/meminfo, /proc/net/dev, /proc/net/tcp, and filesystem stats with zero root privileges."
            }
            SystemCapability::SysfsSensors => {
                "Reads thermal zones, hwmon temperatures, fan RPM, and battery metrics directly from sysfs."
            }
            SystemCapability::ClipboardAccess => {
                "Captures clipboard entries locally via GNOME Meta.Selection D-Bus bridge, wl-paste, or xclip."
            }
            SystemCapability::PipeWireControl => {
                "Inspects PipeWire audio streams via pw-dump and adjusts volumes/mutes via wpctl."
            }
            SystemCapability::PortalInhibit => {
                "Holds a temporary desktop inhibit cookie while Keep Awake is active and releases it immediately on cancel."
            }
            SystemCapability::LogindBacklight => {
                "Adjusts internal laptop panel brightness cleanly via org.freedesktop.login1.Session.SetBrightness."
            }
            SystemCapability::DdcutilI2c => {
                "Communicates with external monitors over DDC/CI using ddcutil when installed."
            }
            SystemCapability::PortalScreenshot => {
                "Uses standard Freedesktop Screenshot & PickColor portals with interactive system permission."
            }
            SystemCapability::DesktopSettings => {
                "Uses gsettings, powerprofilesctl, loginctl, and bluetoothctl for quick toggles."
            }
            SystemCapability::UserCacheWrite => {
                "Writes local SQLite history, notes, and cleans user-confirmed cache/trash targets."
            }
            SystemCapability::AiToolLogs => {
                "Reads Claude Code session logs in ~/.claude/projects to total tokens. Never writes them and never sends anything over the network."
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeaturePreset {
    EssentialsTopBar,
    Developer,
    FullSuite,
    Minimal,
}

impl FeaturePreset {
    pub const fn id(&self) -> &'static str {
        match self {
            FeaturePreset::EssentialsTopBar => "essentials",
            FeaturePreset::Developer => "developer",
            FeaturePreset::FullSuite => "full",
            FeaturePreset::Minimal => "minimal",
        }
    }

    pub const fn title(&self) -> &'static str {
        match self {
            FeaturePreset::EssentialsTopBar => "Top Bar Essentials",
            FeaturePreset::Developer => "Developer Workstation",
            FeaturePreset::FullSuite => "Full Kairo Suite",
            FeaturePreset::Minimal => "Minimal Monitor",
        }
    }

    pub const fn description(&self) -> &'static str {
        match self {
            FeaturePreset::EssentialsTopBar => {
                "Replaces Vitals, Diskspace, Clipboard Indicator, Caffeine, and Brightness with minimal overhead."
            }
            FeaturePreset::Developer => {
                "Top Bar Essentials plus Processes, Port Manager, URL Cleaner, Snippets, Scratchpad, and AI Usage."
            }
            FeaturePreset::FullSuite => {
                "Enables every Kairo module across monitor, clipboard, sound, energy, and tools."
            }
            FeaturePreset::Minimal => "CPU, RAM, Temperature, Network, and Disk readouts only.",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FeatureDescriptor {
    pub feature: KairoFeature,
    pub id: &'static str,
    pub group: FeatureGroup,
    pub title: &'static str,
    pub summary: &'static str,
    pub default_enabled: bool,
    pub top_bar_widget: bool,
    pub capabilities: &'static [SystemCapability],
}

pub const FEATURE_CATALOG: &[FeatureDescriptor] = &[
    FeatureDescriptor {
        feature: KairoFeature::MonitorCpu,
        id: "monitor-cpu",
        group: FeatureGroup::Monitor,
        title: "CPU & Load Monitor",
        summary: "Aggregate and per-core utilization, clock frequency, load average, and 60s sparkline.",
        default_enabled: true,
        top_bar_widget: true,
        capabilities: &[SystemCapability::ProcfsRead],
    },
    FeatureDescriptor {
        feature: KairoFeature::MonitorMemory,
        id: "monitor-memory",
        group: FeatureGroup::Monitor,
        title: "Memory & Swap",
        summary: "Available-aware RAM percentage, cached/buffers breakdown, swap usage, and pressure.",
        default_enabled: true,
        top_bar_widget: true,
        capabilities: &[SystemCapability::ProcfsRead],
    },
    FeatureDescriptor {
        feature: KairoFeature::MonitorTemperature,
        id: "monitor-temperature",
        group: FeatureGroup::Monitor,
        title: "Hardware Temperatures & Fans",
        summary: "Direct /sys/class/hwmon temperature and fan sensors with real chip labels.",
        default_enabled: true,
        top_bar_widget: true,
        capabilities: &[SystemCapability::SysfsSensors],
    },
    FeatureDescriptor {
        feature: KairoFeature::MonitorNetwork,
        id: "monitor-network",
        group: FeatureGroup::Monitor,
        title: "Network Speed & IP",
        summary: "Live download/upload speeds, session totals, local IP, and physical interface filtering.",
        default_enabled: true,
        top_bar_widget: true,
        capabilities: &[SystemCapability::ProcfsRead],
    },
    FeatureDescriptor {
        feature: KairoFeature::MonitorDisk,
        id: "monitor-disk",
        group: FeatureGroup::Monitor,
        title: "Disk & Mounted Volumes",
        summary: "Root and external mount capacity, free space, and top-bar drive percentage.",
        default_enabled: true,
        top_bar_widget: true,
        capabilities: &[SystemCapability::ProcfsRead],
    },
    FeatureDescriptor {
        feature: KairoFeature::MonitorPower,
        id: "monitor-power",
        group: FeatureGroup::Monitor,
        title: "Battery & Power Draw",
        summary: "AC/battery state, charge level, wattage draw, cycle count, and remaining estimate.",
        default_enabled: true,
        top_bar_widget: false,
        capabilities: &[SystemCapability::SysfsSensors],
    },
    FeatureDescriptor {
        feature: KairoFeature::MonitorProcesses,
        id: "monitor-processes",
        group: FeatureGroup::Monitor,
        title: "Top Processes & Kill",
        summary: "On-demand CPU and memory process ranking with safe SIGTERM/SIGKILL actions.",
        default_enabled: true,
        top_bar_widget: false,
        capabilities: &[SystemCapability::ProcfsRead],
    },
    FeatureDescriptor {
        feature: KairoFeature::PortManager,
        id: "port-manager",
        group: FeatureGroup::Monitor,
        title: "Listening Port Manager",
        summary: "Inspect active TCP/UDP listening ports owned by your user without root.",
        default_enabled: true,
        top_bar_widget: false,
        capabilities: &[SystemCapability::ProcfsRead],
    },
    FeatureDescriptor {
        feature: KairoFeature::SystemAlerts,
        id: "system-alerts",
        group: FeatureGroup::Monitor,
        title: "Health Alerts",
        summary: "Desktop alerts for sustained high CPU, thermal spikes, low disk, or low battery.",
        default_enabled: false,
        top_bar_widget: false,
        capabilities: &[SystemCapability::ProcfsRead, SystemCapability::SysfsSensors],
    },
    FeatureDescriptor {
        feature: KairoFeature::ClipboardHistory,
        id: "clipboard-history",
        group: FeatureGroup::ClipboardFiles,
        title: "Clipboard History",
        summary: "Local SQLite history for text, links, files, and images with pin, search, and privacy pause.",
        default_enabled: true,
        top_bar_widget: true,
        capabilities: &[
            SystemCapability::ClipboardAccess,
            SystemCapability::UserCacheWrite,
        ],
    },
    FeatureDescriptor {
        feature: KairoFeature::UrlCleaner,
        id: "url-cleaner",
        group: FeatureGroup::ClipboardFiles,
        title: "Clean URL Tracking Remover",
        summary: "Automatically or manually strip utm_*, fbclid, gclid, igshid, and si tracking tokens.",
        default_enabled: true,
        top_bar_widget: false,
        capabilities: &[SystemCapability::ClipboardAccess],
    },
    FeatureDescriptor {
        feature: KairoFeature::AutoClearClipboard,
        id: "auto-clear-clipboard",
        group: FeatureGroup::ClipboardFiles,
        title: "Auto-Clear Clipboard",
        summary: "Automatically purge unpinned clipboard history on a schedule or shutdown.",
        default_enabled: false,
        top_bar_widget: false,
        capabilities: &[SystemCapability::UserCacheWrite],
    },
    FeatureDescriptor {
        feature: KairoFeature::PlainTextPaste,
        id: "plain-text-paste",
        group: FeatureGroup::ClipboardFiles,
        title: "Plain-Text Strip Copy",
        summary: "One-click copy stripped of rich formatting and excess whitespace.",
        default_enabled: true,
        top_bar_widget: false,
        capabilities: &[SystemCapability::ClipboardAccess],
    },
    FeatureDescriptor {
        feature: KairoFeature::SoundMixer,
        id: "sound-mixer",
        group: FeatureGroup::Sound,
        title: "Per-App Volume Mixer",
        summary: "Adjust PipeWire application stream volumes individually up to 150% boost.",
        default_enabled: true,
        top_bar_widget: false,
        capabilities: &[SystemCapability::PipeWireControl],
    },
    FeatureDescriptor {
        feature: KairoFeature::OutputSwitcher,
        id: "output-switcher",
        group: FeatureGroup::Sound,
        title: "Audio Output & Input Switcher",
        summary: "Switch speakers, headphones, Bluetooth sinks, and microphones in one click.",
        default_enabled: true,
        top_bar_widget: false,
        capabilities: &[SystemCapability::PipeWireControl],
    },
    FeatureDescriptor {
        feature: KairoFeature::MicMute,
        id: "mic-mute",
        group: FeatureGroup::Sound,
        title: "Global Mic Mute",
        summary: "One-click mute across all active audio input sources with top-bar state indicator.",
        default_enabled: true,
        top_bar_widget: true,
        capabilities: &[SystemCapability::PipeWireControl],
    },
    FeatureDescriptor {
        feature: KairoFeature::KeepAwake,
        id: "keep-awake",
        group: FeatureGroup::EnergyDisplay,
        title: "Keep Awake (Caffeine)",
        summary: "Prevent screen blanking and auto-suspend indefinitely or on countdown timers.",
        default_enabled: true,
        top_bar_widget: true,
        capabilities: &[SystemCapability::PortalInhibit],
    },
    FeatureDescriptor {
        feature: KairoFeature::DisplayBrightness,
        id: "display-brightness",
        group: FeatureGroup::EnergyDisplay,
        title: "Internal Display Brightness",
        summary: "Rootless internal panel brightness slider via systemd-logind.",
        default_enabled: true,
        top_bar_widget: false,
        capabilities: &[SystemCapability::LogindBacklight],
    },
    FeatureDescriptor {
        feature: KairoFeature::ExternalDdcBrightness,
        id: "external-ddc-brightness",
        group: FeatureGroup::EnergyDisplay,
        title: "External Monitor DDC/CI Brightness",
        summary: "Control external monitor hardware brightness via ddcutil without blocking UI.",
        default_enabled: true,
        top_bar_widget: false,
        capabilities: &[SystemCapability::DdcutilI2c],
    },
    FeatureDescriptor {
        feature: KairoFeature::QuickToggles,
        id: "quick-toggles",
        group: FeatureGroup::EnergyDisplay,
        title: "Quick System Toggles",
        summary: "Dark mode, power profiles, Bluetooth, Do Not Disturb, lock screen, and empty trash.",
        default_enabled: true,
        top_bar_widget: false,
        capabilities: &[SystemCapability::DesktopSettings],
    },
    FeatureDescriptor {
        feature: KairoFeature::TextSnippets,
        id: "text-snippets",
        group: FeatureGroup::Tools,
        title: "Text Snippets",
        summary: "Searchable text templates supporting {{date}}, {{time}}, {{clipboard}}, and {{uuid}}.",
        default_enabled: true,
        top_bar_widget: false,
        capabilities: &[
            SystemCapability::UserCacheWrite,
            SystemCapability::ClipboardAccess,
        ],
    },
    FeatureDescriptor {
        feature: KairoFeature::Scratchpad,
        id: "scratchpad",
        group: FeatureGroup::Tools,
        title: "Scratchpad Notes",
        summary: "Multi-tab autosaved notes with live stats and Markdown export.",
        default_enabled: true,
        top_bar_widget: false,
        capabilities: &[SystemCapability::UserCacheWrite],
    },
    FeatureDescriptor {
        feature: KairoFeature::ColorPicker,
        id: "color-picker",
        group: FeatureGroup::Tools,
        title: "Screen Color Picker",
        summary: "Pick any pixel via native XDG Portal and copy HEX, RGB, or HSL.",
        default_enabled: true,
        top_bar_widget: false,
        capabilities: &[
            SystemCapability::PortalScreenshot,
            SystemCapability::ClipboardAccess,
        ],
    },
    FeatureDescriptor {
        feature: KairoFeature::ScreenshotCapture,
        id: "screenshot-capture",
        group: FeatureGroup::Tools,
        title: "Screenshot Quick Capture",
        summary: "Trigger interactive native portal screenshot capture from the panel.",
        default_enabled: true,
        top_bar_widget: false,
        capabilities: &[SystemCapability::PortalScreenshot],
    },
    FeatureDescriptor {
        feature: KairoFeature::SystemCleaner,
        id: "system-cleaner",
        group: FeatureGroup::Tools,
        title: "System Cache Cleaner",
        summary: "Scan thumbnail caches, Trash, and user dev caches with explicit confirmation.",
        default_enabled: true,
        top_bar_widget: false,
        capabilities: &[SystemCapability::UserCacheWrite],
    },
    FeatureDescriptor {
        feature: KairoFeature::AiUsage,
        id: "ai-usage",
        group: FeatureGroup::Ai,
        title: "AI Usage Tracker",
        summary: "Claude Code tokens, estimated cost by day, model and session, plus a top-bar cost readout.",
        default_enabled: false,
        top_bar_widget: true,
        capabilities: &[SystemCapability::AiToolLogs],
    },
];

impl KairoFeature {
    pub fn descriptor(&self) -> &'static FeatureDescriptor {
        FEATURE_CATALOG
            .iter()
            .find(|d| d.feature == *self)
            .expect("every KairoFeature variant must exist in FEATURE_CATALOG")
    }

    pub fn from_id(id: &str) -> Option<Self> {
        FEATURE_CATALOG
            .iter()
            .find(|d| d.id == id)
            .map(|d| d.feature)
    }
}

pub fn default_feature_map() -> BTreeMap<KairoFeature, bool> {
    FEATURE_CATALOG
        .iter()
        .map(|d| (d.feature, d.default_enabled))
        .collect()
}

pub fn preset_feature_map(preset: FeaturePreset) -> BTreeMap<KairoFeature, bool> {
    let mut map: BTreeMap<KairoFeature, bool> =
        FEATURE_CATALOG.iter().map(|d| (d.feature, false)).collect();

    let enable = |m: &mut BTreeMap<KairoFeature, bool>, list: &[KairoFeature]| {
        for f in list {
            m.insert(*f, true);
        }
    };

    match preset {
        FeaturePreset::Minimal => {
            enable(
                &mut map,
                &[
                    KairoFeature::MonitorCpu,
                    KairoFeature::MonitorMemory,
                    KairoFeature::MonitorTemperature,
                    KairoFeature::MonitorNetwork,
                    KairoFeature::MonitorDisk,
                ],
            );
        }
        FeaturePreset::EssentialsTopBar => {
            enable(
                &mut map,
                &[
                    KairoFeature::MonitorCpu,
                    KairoFeature::MonitorMemory,
                    KairoFeature::MonitorTemperature,
                    KairoFeature::MonitorNetwork,
                    KairoFeature::MonitorDisk,
                    KairoFeature::MonitorPower,
                    KairoFeature::ClipboardHistory,
                    KairoFeature::UrlCleaner,
                    KairoFeature::PlainTextPaste,
                    KairoFeature::SoundMixer,
                    KairoFeature::OutputSwitcher,
                    KairoFeature::MicMute,
                    KairoFeature::KeepAwake,
                    KairoFeature::DisplayBrightness,
                    KairoFeature::ExternalDdcBrightness,
                    KairoFeature::QuickToggles,
                ],
            );
        }
        FeaturePreset::Developer => {
            map = preset_feature_map(FeaturePreset::EssentialsTopBar);
            enable(
                &mut map,
                &[
                    KairoFeature::MonitorProcesses,
                    KairoFeature::PortManager,
                    KairoFeature::TextSnippets,
                    KairoFeature::Scratchpad,
                    KairoFeature::ColorPicker,
                    KairoFeature::ScreenshotCapture,
                    KairoFeature::AiUsage,
                ],
            );
        }
        FeaturePreset::FullSuite => {
            for d in FEATURE_CATALOG {
                map.insert(d.feature, true);
            }
        }
    }

    map
}

pub fn active_capabilities(enabled: &BTreeMap<KairoFeature, bool>) -> BTreeSet<SystemCapability> {
    let mut set = BTreeSet::new();
    for desc in FEATURE_CATALOG {
        if enabled
            .get(&desc.feature)
            .copied()
            .unwrap_or(desc.default_enabled)
        {
            for cap in desc.capabilities {
                set.insert(*cap);
            }
        }
    }
    set
}

pub fn features_using_capability(
    cap: SystemCapability,
    enabled: &BTreeMap<KairoFeature, bool>,
) -> Vec<&'static FeatureDescriptor> {
    FEATURE_CATALOG
        .iter()
        .filter(|d| {
            enabled
                .get(&d.feature)
                .copied()
                .unwrap_or(d.default_enabled)
                && d.capabilities.contains(&cap)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_covers_all_features_uniquely() {
        let mut ids = BTreeSet::new();
        for desc in FEATURE_CATALOG {
            assert!(ids.insert(desc.id), "duplicate id {}", desc.id);
            assert_eq!(KairoFeature::from_id(desc.id), Some(desc.feature));
        }
        assert_eq!(FEATURE_CATALOG.len(), 26);
    }

    #[test]
    fn minimal_preset_disables_clipboard_and_sound() {
        let map = preset_feature_map(FeaturePreset::Minimal);
        assert_eq!(map.get(&KairoFeature::MonitorCpu), Some(&true));
        assert_eq!(map.get(&KairoFeature::ClipboardHistory), Some(&false));
        assert_eq!(map.get(&KairoFeature::SoundMixer), Some(&false));

        let caps = active_capabilities(&map);
        assert!(caps.contains(&SystemCapability::ProcfsRead));
        assert!(caps.contains(&SystemCapability::SysfsSensors));
        assert!(!caps.contains(&SystemCapability::ClipboardAccess));
        assert!(!caps.contains(&SystemCapability::PipeWireControl));
    }
}
