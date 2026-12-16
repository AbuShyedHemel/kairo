# Changelog

All notable changes to **Kairo** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- **AI Usage** (opt-in): totals Claude Code tokens and estimated cost from its local session logs (`~/.claude/projects`, read-only, nothing uploaded). New page with today / 7-day / 30-day totals, a 14-day cost chart, token mix, per-model and per-session breakdowns; a new top-bar item (tray, GNOME extension, and `Top Bar` page) shows today's cost.
- **Plan limits**: the AI Usage page and a new `AI Plan Limits` top-bar item show how much of your Claude plan's rolling 5-hour and weekly limits is used, with a 24-hour history chart. Read from the history the Claude desktop app keeps (`~/.config/Claude/plan-usage-history.json`); Kairo itself makes no network calls.
- AI Usage update interval (`[ai_usage] refresh_interval_ms`, 250 ms – 60 min, default 20 s), set on the AI Usage page in ms, seconds or minutes and applied without a restart.
- Cost uses Anthropic list prices per model, including 5-minute vs 1-hour cache writes, cache reads, fast mode and web searches; responses logged once per content block are de-duplicated. Log reading is incremental and runs on its own thread, which exists only while the feature is enabled.
- The GNOME extension now draws any top-bar item the daemon describes (icon, text and colour), so items added in later Kairo versions appear without logging out and back in.
- README screenshots (top bar, menu tabs, control panel) and a 35-second demo video (`docs/media/`), made with demo data.
- A 42-second product intro video (`docs/media/kairo-intro.mp4`, 1080p) with animated scenes and an original soundtrack, linked from the README.

### Changed
- Redesigned GNOME extension menu: tabs for System, AI, Clipboard and Controls. System has CPU and memory history charts, temperature and disk bars, and a combined download/upload chart. AI shows today's cost and 5-hour and weekly limit bars. Clipboard has a private-mode switch and the recent items. Controls has Keep Awake and microphone toggles, volume and brightness levels, and shortcuts into Kairo. Charts redraw only while the menu is open.
- Redesigned control panel: grouped sidebar navigation (no more truncated tabs), page titles with subtitles, width-clamped content, and a live daemon status indicator.
- New System page: tinted metric cards with status pills, gradient charts, per-core meters, dual-series download/upload chart, threshold-coloured temperatures, storage meters, a power card, and auto-refreshing process and port tables.
- Daemon audio probe now queries only the default sink/source (2 `wpctl` calls) instead of a full `pw-dump` + per-node sweep every 6 s; the Mixer queries nodes in parallel.
- Disk (`statvfs`) and battery sysfs sampling are throttled to 10 s / 5 s; `/proc` reads reuse one scratch buffer.
- UI reuses a single D-Bus proxy (no per-call property-cache/match setup), caches config, and skips re-rendering unchanged snapshots.
- The AI Plan Limits top-bar item is now a compact two-row stack: the 5-hour session on top and the weekly limit below, each turning amber at 75% and red at 90%.
- **Quit Kairo** at the bottom of the GNOME extension menu's Controls tab, backed by a new `Quit` D-Bus method. The daemon exits cleanly (systemd does not restart it) and starts again at the next login or when the Kairo app is opened.
- With both Download and Upload shown in the GNOME top bar, they now share one compact item: a ⇅ icon with download on the top row and upload below, like the plan-limits item.

### Fixed
- Two daemons running after login (one from the autostart entry, one from the systemd unit). A second copy now finds the bus name taken and exits.
- Network speeds in the GNOME top bar use a short form (`0 B`, `4.4 K`, `19 K`, `3.4 M`; never more than five characters) in a small fixed width beside the arrow, so the other items no longer shift as the speed changes and there is no empty gap. The menu still shows full speeds and has a fixed width too.
- A Kairo app icon stayed in the top bar next to the GNOME extension's items; with the extension active, the daemon's tray icons are now all hidden.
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
