# Linux Permissions & System Capabilities

Kairo only accesses the Linux interfaces required by the modules you enable. You can inspect live capability status inside **Settings -> Permissions & Privacy**.

| Capability | Used By | Linux Interface | Optional? |
|---|---|---|---|
| **Kernel Telemetry Read** | CPU, RAM, Network, Disk, Processes, Ports | `/proc/*`, `statvfs` | Disabling monitor modules stops reads |
| **Hardware Sensor Read** | Temperatures & Fan RPM | `/sys/class/hwmon/*`, `/sys/class/thermal/*` | Disabling Temperature stops reads |
| **Clipboard Access** | Clipboard History, URL Cleaner, Plain Paste | GNOME `Meta.Selection` bridge / headless `wl-paste` (`data-control` only) / `xclip` | Stops completely when Clipboard is disabled |
| **PipeWire Audio Control** | Per-App Volume Mixer, Output Switcher, Mic Mute | `pw-dump` & `wpctl` | Queried only when Sound features are active |
| **XDG Portal Inhibit** | Keep Awake (Caffeine) | `org.freedesktop.portal.Inhibit` / `ScreenSaver` | Cookie released immediately on stop |
| **Backlight Control** | Internal Display Brightness | `org.freedesktop.login1.Session.SetBrightness` (rootless) | Only invoked on slider change |
| **External DDC/CI Control** | External Monitor Brightness | `ddcutil` (I2C `/dev/i2c-*`) | Optional; requires `ddcutil` & `i2c` permissions |
| **XDG Portal Screenshot** | Color Picker & Screenshot Quick Action | `org.freedesktop.portal.Screenshot` | Prompted interactively per action |
| **User Cache Write** | System Cleaner, Scratchpad, SQLite History | `~/.local/share/kairo`, `~/.cache/thumbnails`, Trash | Cleaner requires explicit user confirmation |
