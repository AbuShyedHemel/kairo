#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(grep -m1 '^version = ' "$ROOT_DIR/Cargo.toml" | cut -d'"' -f2)"
ARCH="$(dpkg --print-architecture)"
PKG_NAME="kairo_${VERSION}_${ARCH}"
STAGE_DIR="$ROOT_DIR/target/deb-staging/$PKG_NAME"

echo "==> Building Kairo v${VERSION} release binaries..."
cargo build --release --workspace --manifest-path "$ROOT_DIR/Cargo.toml"

rm -rf "$STAGE_DIR"
mkdir -p \
  "$STAGE_DIR/DEBIAN" \
  "$STAGE_DIR/usr/bin" \
  "$STAGE_DIR/usr/lib/systemd/user" \
  "$STAGE_DIR/usr/share/applications" \
  "$STAGE_DIR/etc/xdg/autostart" \
  "$STAGE_DIR/usr/share/metainfo" \
  "$STAGE_DIR/usr/share/icons/hicolor/scalable/apps" \
  "$STAGE_DIR/usr/share/icons/hicolor/symbolic/apps" \
  "$STAGE_DIR/usr/share/gnome-shell/extensions/kairo@abushyedhemel.github.io"

install -m 0755 "$ROOT_DIR/target/release/kairo-daemon" "$STAGE_DIR/usr/bin/kairo-daemon"
install -m 0755 "$ROOT_DIR/target/release/kairo" "$STAGE_DIR/usr/bin/kairo"

install -m 0644 "$ROOT_DIR/assets/systemd/kairo-daemon.service" "$STAGE_DIR/usr/lib/systemd/user/kairo-daemon.service"
install -m 0644 "$ROOT_DIR/assets/desktop/io.github.abushyedhemel.Kairo.desktop" "$STAGE_DIR/usr/share/applications/io.github.abushyedhemel.Kairo.desktop"
install -m 0644 "$ROOT_DIR/assets/desktop/io.github.abushyedhemel.Kairo-autostart.desktop" "$STAGE_DIR/etc/xdg/autostart/io.github.abushyedhemel.Kairo-autostart.desktop"
install -m 0644 "$ROOT_DIR/assets/desktop/io.github.abushyedhemel.Kairo.metainfo.xml" "$STAGE_DIR/usr/share/metainfo/io.github.abushyedhemel.Kairo.metainfo.xml"

install -m 0644 "$ROOT_DIR/assets/icons/io.github.abushyedhemel.Kairo.svg" \
  "$STAGE_DIR/usr/share/icons/hicolor/scalable/apps/io.github.abushyedhemel.Kairo.svg"
install -m 0644 "$ROOT_DIR/assets/icons/io.github.abushyedhemel.Kairo-symbolic.svg" \
  "$STAGE_DIR/usr/share/icons/hicolor/symbolic/apps/io.github.abushyedhemel.Kairo-symbolic.svg"
install -m 0644 "$ROOT_DIR/assets/icons/status/"*.svg \
  "$STAGE_DIR/usr/share/icons/hicolor/symbolic/apps/"

for size in 16 24 32 48 64 128 256 512; do
  mkdir -p "$STAGE_DIR/usr/share/icons/hicolor/${size}x${size}/apps"
  install -m 0644 "$ROOT_DIR/assets/icons/png/${size}.png" \
    "$STAGE_DIR/usr/share/icons/hicolor/${size}x${size}/apps/io.github.abushyedhemel.Kairo.png"
done

cp -r "$ROOT_DIR/gnome-extension/kairo@abushyedhemel.github.io/"* \
  "$STAGE_DIR/usr/share/gnome-shell/extensions/kairo@abushyedhemel.github.io/"

INSTALLED_KB="$(du -sk "$STAGE_DIR" | awk '{print $1}')"

cat > "$STAGE_DIR/DEBIAN/control" <<EOF
Package: kairo
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${ARCH}
Installed-Size: ${INSTALLED_KB}
Depends: libgtk-4-1 (>= 4.14), libadwaita-1-0 (>= 1.5), libc6, pipewire-bin, wireplumber
Recommends: ddcutil, wl-clipboard, xclip
Maintainer: Abu Shyed Hemel <abushyedhemel01@gmail.com>
Homepage: https://github.com/AbuShyedHemel/kairo
Description: Lightweight modular Linux top-bar monitor and desktop utility suite
 Kairo unifies live CPU, memory, hardware temperatures, network speeds,
 disk capacity, clipboard history, URL cleaning, per-app PipeWire audio mixing,
 Keep Awake, display brightness, snippets, scratchpad, and system cleaner into
 a single modular low-memory Rust daemon and GTK4/Libadwaita control center.
EOF

cat > "$STAGE_DIR/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t /usr/share/icons/hicolor >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications >/dev/null 2>&1 || true
fi
exit 0
EOF
chmod 0755 "$STAGE_DIR/DEBIAN/postinst"

mkdir -p "$ROOT_DIR/dist"
dpkg-deb --build --root-owner-group "$STAGE_DIR" "$ROOT_DIR/dist/${PKG_NAME}.deb"
echo "==> Created $ROOT_DIR/dist/${PKG_NAME}.deb"
