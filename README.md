<p align="center">
  <img src="assets/icons/io.github.abushyedhemel.Kairo.svg" width="128" height="128" alt="Kairo app icon">
</p>

<h1 align="center">Kairo</h1>

<p align="center">
  Lightweight, modular Linux top-bar monitor and desktop utility suite.<br>
  One tiny daemon replacing half a dozen heavy extensions — enable only what you use.
</p>

<p align="center">
  <a href="https://github.com/AbuShyedHemel/kairo/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/AbuShyedHemel/kairo/ci.yml?branch=main&label=CI" alt="CI Status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue" alt="License GPL-3.0-or-later"></a>
  <a href="#install"><img src="https://img.shields.io/badge/platform-Linux%20(Wayland%20%26%20X11)-2ea44f" alt="Linux Wayland and X11"></a>
  <a href="#architecture"><img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20GTK4%20%2B%20Libadwaita-orange" alt="Built with Rust, GTK4 and Libadwaita"></a>
</p>

---

## Screenshots

<p align="center">
  <a href="docs/media/kairo-intro.mp4"><img src="docs/media/kairo-intro-poster.jpg" width="860" alt="Watch the Kairo product intro video (42 seconds, with music)"></a>
  <br>
  <sub>▶ <a href="docs/media/kairo-intro.mp4">Watch the 42-second product intro</a> (1080p, with music)</sub>
</p>

<p align="center">
  <img src="docs/media/kairo-demo.gif" width="860" alt="Kairo demo: top-bar stats, the tabbed menu (System, AI, Clipboard, Controls) and the control panel">
  <br>
  <sub>35-second tour · <a href="docs/media/kairo-demo.mp4">download the MP4 (1280×720)</a></sub>
</p>

**Top bar** (GNOME extension): AI cost, 5-hour / weekly plan limits, CPU, RAM, temperature, download / upload and disk, each in a fixed width so the bar never shifts.

<p align="center">
  <img src="docs/media/topbar.png" alt="Kairo items in the GNOME top bar">
</p>

**Top-bar menu**: live charts and quick controls in four tabs.

<p align="center">
  <img src="docs/media/menu-tabs.png" alt="Kairo top-bar menu: System, AI, Clipboard and Controls tabs">
</p>

**Control panel**

| System | AI Usage | Top Bar |
|:---:|:---:|:---:|
| <img src="docs/media/app-system.png" alt="System page with processor, memory, temperature and network cards"> | <img src="docs/media/app-ai-usage.png" alt="AI Usage page with plan limits, cost totals and daily cost chart"> | <img src="docs/media/app-topbar.png" alt="Top Bar page for choosing and ordering items"> |

<sub>Screenshots use made-up demo data.</sub>

---

## Why Kairo?

Linux users often stack five or six separate panel extensions and tray apps just to see live **CPU, RAM, real hardware temperatures, network speeds, disk usage, clipboard history, per-app volume, keep-awake, and display brightness**. Each extra runtime burns memory, schedules independent polling loops, and scatters settings across different tools.

- **Ultra-lightweight pure-Rust background daemon (`kairo-daemon`)**: No GTK or OpenGL loaded in the background — reads `/proc` and `/sys` directly with pre-allocated buffers for minimal RAM and near-zero CPU wakeups.
- **Enable only what you use (Modular Features Hub)**: Disabled modules tear down their pollers and listeners completely (0% CPU), while preserving your settings.
- **Universal Linux + Native GNOME Top Bar**:
  - Works out of the box on **Ubuntu, Fedora, Arch, KDE Plasma, XFCE, Cinnamon, Sway/Waybar, and Hyprland** via standard `StatusNotifierItem` (`AppIndicator`) + GTK4/Libadwaita panel.
  - Includes an optional zero-polling **GNOME Shell Top-Bar Bridge Extension** (`kairo@abushyedhemel.github.io`) for GNOME 45–50+ that renders individual native inline pills (`CPU`, `RAM`, `Temp`, `Net ↓/↑`, `Disk`, `Caffeine`, `Mic`, `Clipboard`) straight in the top bar over D-Bus.
- **Local-first & Private by default**: Zero accounts, zero analytics, zero telemetry. Everything stays on your machine.
- **Future cross-platform core**: Core state, config, SQLite stores, URL cleaner, and traits live in OS-agnostic `kairo-core` + `kairo-platform` crates designed so a Windows backend can plug in cleanly later.

---

## Modular Feature Suites

### System Monitor
- **CPU**: Total utilization, per-core bars, load average, current frequency, and 60-sample sparkline history.
- **Memory & Swap**: Available-aware RAM calculation, swap, cache/buffers breakdown, and memory pressure.
- **Hardware Temperatures & Fans**: Direct `/sys/class/hwmon` & `/sys/class/thermal` discovery with real sensor labels (`Package id 0`, `Core 0`, `Tctl`, `NVMe`, `acpitz`) and fan RPM — no broken `...` readouts.
- **Network**: Live download/upload speed, session totals, active interface & local IP, with smart filtering of virtual bridges (`docker*`, `veth*`, `br-*`, `lo`) by default.
- **Storage / Disk**: Mounted volume inspection (`statvfs`), selectable primary top-bar mount (`/`), used/free breakdown.
- **Power & Battery**: AC/Battery state, percentage, live wattage, cycle count, and time estimate.
- **Processes, Ports & Alerts**: Top CPU/RAM processes with safe terminate/kill, listening TCP/UDP port inspector (rootless user inode resolution), and desktop alert thresholds.

### Clipboard History & URL Cleaner
- **Local SQLite Clipboard History**: Captures text, file URIs, and image previews locally with instant search (plain or regex), pinned favorites, plain-text copy, private/incognito pause mode, and auto-clear timers.
- **URL Cleaner**: Strips tracking query parameters (`utm_*`, `fbclid`, `gclid`, `igshid`, `si`, `mc_*`, etc.) automatically on copy or manually on demand.

### Sound & Microphone (PipeWire / WirePlumber)
- **Per-App Volume Mixer**: Adjust volume per application stream from `0%` up to **`150%` boost**, plus per-app mute.
- **Output / Input Switcher & Mic Mute**: Switch default audio sinks/sources and toggle global microphone mute across all input sources.

### Energy, Display & Quick Toggles
- **Keep Awake (Caffeine)**: Timer presets (`15m`, `30m`, `1h`, `2h`, `∞`) via XDG Desktop Portal / ScreenSaver D-Bus inhibit cookies.
- **Display Brightness**: Rootless internal laptop backlight control (`systemd-logind` `SetBrightness`) + external monitor DDC/CI control (`ddcutil`).
- **Quick Toggles**: Dark/Light mode, Power Profile, Bluetooth, Do Not Disturb, Lock Screen, and Empty Trash.

### AI Usage (opt-in)
- **Claude Code tokens & estimated cost**: Today, last 7 and 30 days, a 14-day cost chart, token mix (input, output, cache write, cache read), per-model and per-session breakdowns, and an optional top-bar readout of today's cost.
- **Plan limits**: 5-hour and weekly limit used (%), a 24-hour history chart, and an optional `5h 42% · Wk 18%` top-bar item. Read from the Claude desktop app's own history file, so it needs the desktop app installed and signed in.
- **Local and read-only**: Parses Claude Code's own session logs in `~/.claude/projects` (or `$CLAUDE_CONFIG_DIR`) incrementally; nothing is uploaded. Costs are estimates at Anthropic API list prices; Pro and Max plans are not billed per token.

### Everyday Productivity Tools
- **Text Snippets**: Searchable snippet library with dynamic `{{date}}`, `{{time}}`, `{{datetime}}`, `{{clipboard}}`, and `{{uuid}}` variables.
- **Scratchpad**: Multi-tab autosaved notes with live character/word counts and `.md` export.
- **Color Picker & Screenshot**: Native `xdg-desktop-portal` screen color picker (copies `HEX`, `rgb()`, `hsl()`) and interactive screenshot capture.
- **System Cleaner**: Safe, explicit-confirmation cleaner for user thumbnail caches, XDG Trash, and user dev caches.

---

## Install

### Option 1: Debian / Ubuntu (`.deb` package)

```bash
# Build or download the .deb package
./packaging/build-deb.sh
sudo dpkg -i dist/kairo_*_amd64.deb
```

### Option 2: Build from Source (Any Linux Distro)

**Build dependencies (Ubuntu / Debian):**
```bash
sudo apt-get update
sudo apt-get install -y cargo rustc pkg-config libgtk-4-dev libadwaita-1-dev libsqlite3-dev
```

**Build & install:**
```bash
git clone https://github.com/AbuShyedHemel/kairo.git
cd kairo
cargo build --release --workspace
./packaging/install.sh
```

**Optional GNOME Shell Top-Bar Bridge Extension (GNOME 45–50+):**
```bash
gnome-extensions enable kairo@abushyedhemel.github.io
```

### CLI Usage

```bash
kairo --panel system      # Open unified panel to System Monitor
kairo --panel clipboard   # Open Clipboard History
kairo --settings          # Open Features Hub & Settings
kairo status --json       # Print live hardware snapshot as JSON
kairo keep-awake 30m      # Keep system awake for 30 minutes
kairo mic-mute            # Toggle global mic mute
kairo clean-url "https://example.com/?utm_source=x&id=42"
```

---

## Uninstall

```bash
./packaging/uninstall.sh          # Keep config & clipboard history
./packaging/uninstall.sh --purge  # Remove binaries, service, extension, and local data
```

---

## Documentation

- [Architecture](docs/ARCHITECTURE.md) — Crate layout, zero-polling D-Bus flow, and Windows portability boundary
- [Permissions](docs/PERMISSIONS.md) — Every Linux portal, sysfs interface, and tool Kairo uses
- [Privacy](docs/PRIVACY.md) — Local-first data storage guarantees
- [Contributing](CONTRIBUTING.md) — Branch protection rules, PR flow, and code standards
- [Security](SECURITY.md) — Responsible vulnerability reporting

---

## License

Source code is licensed under [GPL-3.0-or-later](LICENSE). The **Kairo** name, logo, and icon assets are governed by [TRADEMARKS.md](TRADEMARKS.md).
