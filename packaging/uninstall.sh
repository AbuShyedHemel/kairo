#!/usr/bin/env bash
set -euo pipefail

PURGE="${1:-}"
BIN_DIR="${HOME}/.local/bin"
SHARE_DIR="${HOME}/.local/share"
CFG_DIR="${HOME}/.config"

if command -v systemctl >/dev/null 2>&1; then
  systemctl --user disable --now kairo-daemon.service >/dev/null 2>&1 || true
fi
if command -v gnome-extensions >/dev/null 2>&1; then
  gnome-extensions disable kairo@abushyedhemel.github.io >/dev/null 2>&1 || true
fi
pkill -x kairo-daemon >/dev/null 2>&1 || true

rm -f \
  "$BIN_DIR/kairo-daemon" \
  "$BIN_DIR/kairo" \
  "$SHARE_DIR/applications/io.github.abushyedhemel.Kairo.desktop" \
  "$CFG_DIR/autostart/io.github.abushyedhemel.Kairo-autostart.desktop" \
  "$CFG_DIR/systemd/user/kairo-daemon.service" \
  "$SHARE_DIR/icons/hicolor/scalable/apps/io.github.abushyedhemel.Kairo.svg" \
  "$SHARE_DIR/icons/hicolor/symbolic/apps/io.github.abushyedhemel.Kairo-symbolic.svg" \
  "$SHARE_DIR/icons/hicolor/symbolic/apps/kairo-"*.svg

for size in 16 24 32 48 64 128 256 512; do
  rm -f "$SHARE_DIR/icons/hicolor/${size}x${size}/apps/io.github.abushyedhemel.Kairo.png"
done

rm -rf "$SHARE_DIR/gnome-shell/extensions/kairo@abushyedhemel.github.io"

if [ "$PURGE" = "--purge" ]; then
  rm -rf "$CFG_DIR/kairo" "$SHARE_DIR/kairo"
  echo "==> Removed Kairo binaries, extension, config, and local data."
else
  echo "==> Removed Kairo binaries and extension (config & history preserved; pass --purge to wipe)."
fi
