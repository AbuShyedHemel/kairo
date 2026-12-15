# Kairo Architecture

## Design Principles

1. **Split Daemon + On-Demand UI**:
   - `kairo-daemon` is pure Rust with zero GTK4/OpenGL initialization. It runs continuously using minimal RSS memory and low CPU wakeups.
   - `kairo` (`kairo-ui`) is a GTK4 + Libadwaita control center and CLI client that connects over D-Bus (`io.github.abushyedhemel.Kairo`), launching on demand when the user opens a panel or settings window.
2. **Modular Feature Gating**:
   - Every utility belongs to `KairoFeature` (`kairo-core/src/features.rs`).
   - Disabled modules do not schedule telemetry timers, clipboard watchers, or PipeWire polls.
3. **Cross-Platform Core Boundary**:
   - `kairo-core`: OS-independent data models, feature catalog, TOML config, SQLite clipboard history, URL tracking-param sanitizer, snippet expansion, and scratchpad storage.
   - `kairo-platform`: Trait definitions (`TelemetryBackend`, `AudioBackend`, `DisplayBackend`, `PowerBackend`, `CleanerBackend`, `ProcessBackend`).
   - `kairo-platform-linux`: Linux implementations (`/proc`, `/sys/class/hwmon`, `statvfs`, `wpctl`/`pw-dump`, `logind`, `ddcutil`, Freedesktop Portals).
   - Future `kairo-platform-windows`: Can implement the exact same `kairo-platform` traits without modifying core logic.

## D-Bus Surface

- Daemon bus name: `io.github.abushyedhemel.Kairo.Daemon`
- Object path: `/io/github/abushyedhemel/Kairo/Daemon`
- Application ID (`GtkApplication`): `io.github.abushyedhemel.Kairo`
- Consumed by:
  - `kairo` (GTK4/Libadwaita UI & CLI)
  - `kairo@abushyedhemel.github.io` (optional thin GNOME Shell top-bar bridge extension)
  - Built-in `StatusNotifierItem` (`org.kde.StatusNotifierItem` + `com.canonical.dbusmenu`) for universal Linux panel integration.
