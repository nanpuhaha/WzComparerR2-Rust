#!/usr/bin/env bash
set -euo pipefail

# Build macOS DMG installer for WzComparerR2 (wz-gui)
# Usage: ./packaging/macos/build-dmg.sh <path-to-wz-gui-binary> <output-dir> [arch]

GUI_BIN="${1:-target/release/wz-gui}"
OUT_DIR="${2:-dist}"
ARCH="${3:-aarch64}"

if [ ! -f "$GUI_BIN" ]; then
    echo "Error: wz-gui binary not found at $GUI_BIN"
    exit 1
fi

mkdir -p "$OUT_DIR"
STAGING_DIR=$(mktemp -d -t wzcr2-dmg-XXXXXX)
trap 'rm -rf "$STAGING_DIR"' EXIT

APP_DIR="$STAGING_DIR/WzComparerR2.app"
CONTENTS_DIR="$APP_DIR/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"

mkdir -p "$MACOS_DIR" "$RESOURCES_DIR"

# Copy binary
cp "$GUI_BIN" "$MACOS_DIR/wz-gui"
chmod +x "$MACOS_DIR/wz-gui"

# Copy Info.plist
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cp "$SCRIPT_DIR/Info.plist" "$CONTENTS_DIR/Info.plist"

# Optional icon
if [ -f "$SCRIPT_DIR/AppIcon.icns" ]; then
    cp "$SCRIPT_DIR/AppIcon.icns" "$RESOURCES_DIR/AppIcon.icns"
fi

# Link Applications folder
ln -s /Applications "$STAGING_DIR/Applications"

DMG_NAME="wz-gui-macos-${ARCH}.dmg"
DMG_PATH="$OUT_DIR/$DMG_NAME"
rm -f "$DMG_PATH"

echo "Creating DMG at $DMG_PATH..."
if command -v hdiutil >/dev/null 2>&1; then
    if hdiutil create \
        -volname "WzComparerR2" \
        -srcfolder "$STAGING_DIR" \
        -ov \
        -format UDZO \
        "$DMG_PATH" 2>/dev/null; then
        echo "Successfully generated $DMG_PATH"
    else
        echo "Warning: hdiutil create failed in sandbox/restricted environment. Generating .tar.gz bundle fallback."
        tar -czf "$OUT_DIR/wz-gui-macos-${ARCH}.tar.gz" -C "$STAGING_DIR" "WzComparerR2.app"
        echo "Generated $OUT_DIR/wz-gui-macos-${ARCH}.tar.gz"
    fi
else
    echo "Warning: hdiutil not available in non-macOS environment. Generating .tar.gz bundle fallback."
    tar -czf "$OUT_DIR/wz-gui-macos-${ARCH}.tar.gz" -C "$STAGING_DIR" "WzComparerR2.app"
    echo "Generated $OUT_DIR/wz-gui-macos-${ARCH}.tar.gz"
fi
