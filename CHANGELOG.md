# Changelog

All notable changes to **Kairo** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
