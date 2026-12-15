# Contributing to Kairo

Thank you for helping make **Kairo** fast, lightweight, and rock-solid for every Linux user!

## Branch & Pull Request Workflow

The `main` branch is **protected**:
- Direct pushes and direct merges to `main` are blocked.
- All changes must arrive through a Pull Request from a fork or feature branch (`feat/...`, `fix/...`, `docs/...`).
- Required CI checks (`ci / test-and-lint` and `ci / package-deb`) must pass before merging.

### Local Setup

```bash
git clone https://github.com/AbuShyedHemel/kairo.git
cd kairo
git checkout -b feat/my-change
```

### Prerequisites (Ubuntu / Debian)

```bash
sudo apt-get update
sudo apt-get install -y cargo rustc pkg-config libgtk-4-dev libadwaita-1-dev libsqlite3-dev
```

### Before Opening a PR

Run formatting, lints, and the full test suite:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

### Architecture Rules

1. **Keep `kairo-daemon` GTK-free**: Never pull `gtk4`, `libadwaita`, or OpenGL dependencies into `kairo-core`, `kairo-platform`, `kairo-platform-linux`, or `kairo-daemon`.
2. **Respect Feature Gating**: Every new capability must register in `KairoFeature` and allocate zero background pollers or listeners when disabled.
3. **Preserve Cross-Platform Boundaries**: Put OS-agnostic domain logic in `kairo-core` and OS-specific implementation behind `kairo-platform` traits so future Windows support stays clean.
4. **No Telemetry or Hidden Network Calls**: Never introduce analytics, crash-upload beacons, or unrequested network requests.
