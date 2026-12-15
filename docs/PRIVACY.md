# Privacy Policy (Local-First)

**Kairo collects zero telemetry, zero analytics, and requires no account.**

## What Stays Strictly Local
- **Configuration**: `~/.config/kairo/config.toml`
- **Clipboard History & Snippets**: `~/.local/share/kairo/clipboard.db`, `~/.local/share/kairo/clipboard-blobs/`, and `~/.local/share/kairo/snippets.json`
- **Scratchpad Notes**: `~/.local/share/kairo/scratchpad/`
- **Telemetry Buffers**: Held solely in memory (60-sample ring buffers) and never persisted or uploaded.

## Explicit Opt-In Network Operations
Kairo makes **zero background network requests**. The only network call Kairo can perform is:
- Optional **Public IP lookup** inside the Network card when explicitly enabled by the user.

## Protecting Sensitive Clipboard Data
- **Private / Incognito Mode** pauses clipboard capture at any time with one click.
- **Excluded Apps** prevents capturing copies from password managers when source metadata is available.
- **Auto-Clear Timer** wipes clipboard history automatically on your schedule.
