#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(grep -m1 '^version = ' "$ROOT_DIR/Cargo.toml" | cut -d'"' -f2)"
ARCH="$(uname -m)"
BUNDLE_NAME="kairo-${VERSION}-linux-${ARCH}"
STAGE_DIR="$ROOT_DIR/target/tar-staging/$BUNDLE_NAME"

cargo build --release --workspace --manifest-path "$ROOT_DIR/Cargo.toml"

rm -rf "$STAGE_DIR"
mkdir -p "$STAGE_DIR/bin" "$STAGE_DIR/assets" "$STAGE_DIR/gnome-extension" "$STAGE_DIR/packaging"

install -m 0755 "$ROOT_DIR/target/release/kairo-daemon" "$STAGE_DIR/bin/kairo-daemon"
install -m 0755 "$ROOT_DIR/target/release/kairo" "$STAGE_DIR/bin/kairo"
cp -r "$ROOT_DIR/assets/"* "$STAGE_DIR/assets/"
cp -r "$ROOT_DIR/gnome-extension/kairo@abushyedhemel.github.io" "$STAGE_DIR/gnome-extension/"
install -m 0755 "$ROOT_DIR/packaging/install.sh" "$STAGE_DIR/packaging/install.sh"
install -m 0755 "$ROOT_DIR/packaging/uninstall.sh" "$STAGE_DIR/packaging/uninstall.sh"
install -m 0644 "$ROOT_DIR/README.md" "$ROOT_DIR/LICENSE" "$STAGE_DIR/"

mkdir -p "$ROOT_DIR/dist"
tar -C "$ROOT_DIR/target/tar-staging" -czf "$ROOT_DIR/dist/${BUNDLE_NAME}.tar.gz" "$BUNDLE_NAME"
echo "==> Created $ROOT_DIR/dist/${BUNDLE_NAME}.tar.gz"
