# Changelog

All notable changes to **Kairo** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed
- Redesigned control panel: grouped sidebar navigation (no more truncated tabs), page titles with subtitles, width-clamped content, and a live daemon status indicator.
- New System page: tinted metric cards with status pills, gradient charts, per-core meters, dual-series download/upload chart, threshold-coloured temperatures, storage meters, a power card, and auto-refreshing process and port tables.
- Daemon audio probe now queries only the default sink/source (2 `wpctl` calls) instead of a full `pw-dump` + per-node sweep every 6 s; the Mixer queries nodes in parallel.
- Disk (`statvfs`) and battery sysfs sampling are throttled to 10 s / 5 s; `/proc` reads reuse one scratch buffer.
- UI reuses a single D-Bus proxy (no per-call property-cache/match setup), caches config, and skips re-rendering unchanged snapshots.

### Fixed
- Zombie (`<defunct>`) processes accumulating under the daemon after opening panels or copying to the clipboard.
- Clipboard capture silently dropping copies larger than 64 KiB (pipe-buffer deadlock).
- CPU frequency reported from `cpu0` only; now averaged across all cores (with `/proc/cpuinfo` fallback).
- Unreadable batteries reported as "0%"; battery level now falls back to energy/charge ratios and is hidden when unknown. Time-left also works on charge-reporting batteries.
- Process list showing 0.0% CPU for every process on first open; truncated 15-char process names are expanded from `cmdline`.
- `/proc/mounts` octal escapes other than `\040` and duplicate bind-mount/subvolume rows in storage.

## [0.1.0] - 2026-12-15

### Added
- Initial release of **Kairo** modular top-bar monitor and Linux utility suite.
- Pure-Rust `kairo-daemon` with direct `/proc` and `/sys` telemetry (CPU, per-core, RAM/swap, `/sys/class/hwmon` thermal sensors, physical-filtered network speeds, mounted disks, battery/power, top processes, and user-owned listening ports).
- SQLite-backed Clipboard History with text/image/file tracking, pinning, search, plain-text copy, private mode, auto-clear, and automatic/manual URL tracking-parameter cleaner.
- PipeWire/WirePlumber per-app volume mixer (with up to 150% boost), output/input switcher, and global mic mute.
- Keep Awake (D-Bus Portal/ScreenSaver inhibit), internal `logind` backlight + external `ddcutil` brightness control, and quick system toggles.
- Text Snippets (`{{date}}`, `{{time}}`, `{{clipboard}}`, `{{uuid}}`), multi-tab Markdown Scratchpad, native Portal Color Picker & Screenshot triggers, and safe System Cleaner.
- Universal `StatusNotifierItem` tray integration (`XAyatanaLabel` + `DBusMenu`) plus optional zero-polling GNOME Shell 45–50+ Top-Bar Bridge Extension.
- GTK4 + Libadwaita Control Panel, Modular Features Hub, and Permissions Transparency portal.
- Debian `.deb` and portable `.tar.gz` packaging scripts, systemd user service, custom SVG/PNG icons, and AppStream MetaInfo.
