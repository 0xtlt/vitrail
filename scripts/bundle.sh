#!/bin/bash
# Builds dist/Vitrail.app and dist/Vitrail-<arch>.dmg.
#
#   bash scripts/bundle.sh            # host architecture
#   bash scripts/bundle.sh arm64      # Apple silicon
#   bash scripts/bundle.sh x86_64     # Intel
set -euo pipefail

cd "$(dirname "$0")/.."

ARCH="${1:-$(uname -m)}"
APP_NAME="Vitrail"
BIN_NAME="vitrail"
BUNDLE_DIR="dist/${APP_NAME}.app"
DMG_DIR="dist/dmg"

case "$ARCH" in
  arm64 | aarch64) ARCH="arm64"; RUST_TARGET="aarch64-apple-darwin" ;;
  x86_64 | amd64) ARCH="x86_64"; RUST_TARGET="x86_64-apple-darwin" ;;
  *) echo "Unsupported architecture: $ARCH (use arm64 or x86_64)" >&2; exit 1 ;;
esac
DMG_PATH="dist/${APP_NAME}-${ARCH}.dmg"

export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-14.0}"

HOST_TARGET="$(rustc -vV | sed -n 's/^host: //p')"
target_installed() {
  command -v rustup >/dev/null 2>&1 && rustup target list --installed 2>/dev/null | grep -qx "$1"
}

echo "Building ${APP_NAME} for ${ARCH} (${RUST_TARGET}, macOS ${MACOSX_DEPLOYMENT_TARGET}+)..."
if [ "$RUST_TARGET" = "$HOST_TARGET" ] && ! target_installed "$RUST_TARGET"; then
  # Native build: the host toolchain needs no extra target.
  cargo build --release --locked
  BIN_PATH="target/release/${BIN_NAME}"
else
  if command -v rustup >/dev/null 2>&1 && ! target_installed "$RUST_TARGET"; then
    rustup target add "$RUST_TARGET"
  fi
  cargo build --release --locked --target "$RUST_TARGET"
  BIN_PATH="target/${RUST_TARGET}/release/${BIN_NAME}"
fi

echo "Creating app bundle..."
rm -rf "$BUNDLE_DIR" "$DMG_DIR" "$DMG_PATH"
mkdir -p "$BUNDLE_DIR/Contents/MacOS" "$BUNDLE_DIR/Contents/Resources"
cp "$BIN_PATH" "$BUNDLE_DIR/Contents/MacOS/${APP_NAME}"
cp Info.plist "$BUNDLE_DIR/Contents/Info.plist"
cp Vitrail.icns "$BUNDLE_DIR/Contents/Resources/Vitrail.icns"
plutil -lint "$BUNDLE_DIR/Contents/Info.plist" >/dev/null

echo "Creating DMG..."
mkdir -p "$DMG_DIR"
cp -R "$BUNDLE_DIR" "$DMG_DIR/"
ln -s /Applications "$DMG_DIR/Applications"
hdiutil create -volname "$APP_NAME" \
  -srcfolder "$DMG_DIR" \
  -ov -format UDZO \
  "$DMG_PATH"
rm -rf "$DMG_DIR"

echo "Done: $BUNDLE_DIR and $DMG_PATH"
