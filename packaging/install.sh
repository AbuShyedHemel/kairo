#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_DIR="${HOME}/.local/bin"
SHARE_DIR="${HOME}/.local/share"
CFG_DIR="${HOME}/.config"

if [ -d "$ROOT_DIR/bin" ]; then
  DAEMON_BIN="$ROOT_DIR/bin/kairo-daemon"
  UI_BIN="$ROOT_DIR/bin/kairo"
  EXT_SRC="$ROOT_DIR/gnome-extension/kairo@abushyedhemel.github.io"
else
  DAEMON_BIN="$ROOT_DIR/target/release/kairo-daemon"
  UI_BIN="$ROOT_DIR/target/release/kairo"
  EXT_SRC="$ROOT_DIR/gnome-extension/kairo@abushyedhemel.github.io"
fi

if [ ! -x "$DAEMON_BIN" ] || [ ! -x "$UI_BIN" ]; then
  echo "Release binaries not found. Run 'cargo build --release --workspace' first." >&2
  exit 1
fi

mkdir -p \
  "$BIN_DIR" \
  "$SHARE_DIR/applications" \
  "$CFG_DIR/autostart" \
  "$CFG_DIR/systemd/user" \
  "$SHARE_DIR/icons/hicolor/scalable/apps" \
  "$SHARE_DIR/icons/hicolor/symbolic/apps"

install -m 0755 "$DAEMON_BIN" "$BIN_DIR/kairo-daemon"
install -m 0755 "$UI_BIN" "$BIN_DIR/kairo"

sed "s|^Exec=kairo-daemon|Exec=${BIN_DIR}/kairo-daemon|" \
  "$ROOT_DIR/assets/desktop/io.github.abushyedhemel.Kairo-autostart.desktop" \
  > "$CFG_DIR/autostart/io.github.abushyedhemel.Kairo-autostart.desktop"

sed "s|^Exec=kairo|Exec=${BIN_DIR}/kairo|" \
  "$ROOT_DIR/assets/desktop/io.github.abushyedhemel.Kairo.desktop" \
  > "$SHARE_DIR/applications/io.github.abushyedhemel.Kairo.desktop"

sed "s|^ExecStart=/usr/bin/kairo-daemon|ExecStart=${BIN_DIR}/kairo-daemon|" \
  "$ROOT_DIR/assets/systemd/kairo-daemon.service" \
  > "$CFG_DIR/systemd/user/kairo-daemon.service"

install -m 0644 "$ROOT_DIR/assets/icons/io.github.abushyedhemel.Kairo.svg" \
  "$SHARE_DIR/icons/hicolor/scalable/apps/io.github.abushyedhemel.Kairo.svg"
install -m 0644 "$ROOT_DIR/assets/icons/io.github.abushyedhemel.Kairo-symbolic.svg" \
  "$SHARE_DIR/icons/hicolor/symbolic/apps/io.github.abushyedhemel.Kairo-symbolic.svg"
install -m 0644 "$ROOT_DIR/assets/icons/status/"*.svg \
  "$SHARE_DIR/icons/hicolor/symbolic/apps/"

for size in 16 24 32 48 64 128 256 512; do
  mkdir -p "$SHARE_DIR/icons/hicolor/${size}x${size}/apps"
  install -m 0644 "$ROOT_DIR/assets/icons/png/${size}.png" \
    "$SHARE_DIR/icons/hicolor/${size}x${size}/apps/io.github.abushyedhemel.Kairo.png"
done

if [ -d "$EXT_SRC" ]; then
  if command -v gnome-extensions >/dev/null 2>&1; then
    TMP_EXT_DIR="$(mktemp -d)"
    gnome-extensions pack --force -o "$TMP_EXT_DIR" "$EXT_SRC" >/dev/null 2>&1 || true
    ZIP_PATH="$TMP_EXT_DIR/kairo@abushyedhemel.github.io.shell-extension.zip"
    if [ -f "$ZIP_PATH" ]; then
      gnome-extensions install --force "$ZIP_PATH" >/dev/null 2>&1 || true
    fi
    rm -rf "$TMP_EXT_DIR"
  fi
  EXT_DST="$SHARE_DIR/gnome-shell/extensions/kairo@abushyedhemel.github.io"
  mkdir -p "$EXT_DST"
  cp -r "$EXT_SRC/"* "$EXT_DST/"
  echo "==> Installed GNOME Shell Top-Bar Bridge Extension to $EXT_DST"
  echo "    Enable with: gnome-extensions enable kairo@abushyedhemel.github.io"
fi

if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "$SHARE_DIR/icons/hicolor" >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q "$SHARE_DIR/applications" >/dev/null 2>&1 || true
fi

if command -v systemctl >/dev/null 2>&1; then
  systemctl --user daemon-reload >/dev/null 2>&1 || true
  systemctl --user enable --now kairo-daemon.service >/dev/null 2>&1 || true
fi

echo "==> Kairo installed cleanly into $BIN_DIR"
