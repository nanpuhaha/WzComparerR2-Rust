#!/usr/bin/env bash
set -euo pipefail

# Build Linux AppImage for WzComparerR2 (wz-gui)
# Usage: ./packaging/linux/build-appimage.sh <path-to-wz-gui-binary> <output-dir> [arch]

GUI_BIN="${1:-target/release/wz-gui}"
OUT_DIR="${2:-dist}"
ARCH="${3:-x86_64}"

if [ ! -f "$GUI_BIN" ]; then
    echo "Error: wz-gui binary not found at $GUI_BIN"
    exit 1
fi

mkdir -p "$OUT_DIR"
STAGING_DIR=$(mktemp -d -t wzd-appimage-XXXXXX)
trap 'rm -rf "$STAGING_DIR"' EXIT

APP_DIR="$STAGING_DIR/AppDir"
mkdir -p "$APP_DIR/usr/bin" "$APP_DIR/usr/share/applications" "$APP_DIR/usr/share/icons/hicolor/256x256/apps"

# Copy binary
cp "$GUI_BIN" "$APP_DIR/usr/bin/wz-gui"
chmod +x "$APP_DIR/usr/bin/wz-gui"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# Copy desktop file and launcher
cp "$SCRIPT_DIR/wz-gui.desktop" "$APP_DIR/wz-gui.desktop"
cp "$SCRIPT_DIR/wz-gui.desktop" "$APP_DIR/usr/share/applications/wz-gui.desktop"
cp "$SCRIPT_DIR/AppRun" "$APP_DIR/AppRun"
chmod +x "$APP_DIR/AppRun"

# Dummy 256x256 transparent PNG if no icon exists
if [ -f "$SCRIPT_DIR/wz-gui.png" ]; then
    cp "$SCRIPT_DIR/wz-gui.png" "$APP_DIR/wz-gui.png"
    cp "$SCRIPT_DIR/wz-gui.png" "$APP_DIR/usr/share/icons/hicolor/256x256/apps/wz-gui.png"
else
    # Create minimal 1x1 png as fallback placeholder
    printf '\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x06\x00\x00\x00\x1f\x15c4\x00\x00\x00\nIDATx\x9cc\x00\x01\x00\x00\x05\x00\x01\r\n-\xb4\x00\x00\x00\x00IEND\xaeB`\x82' > "$APP_DIR/wz-gui.png"
    cp "$APP_DIR/wz-gui.png" "$APP_DIR/usr/share/icons/hicolor/256x256/apps/wz-gui.png"
fi

APPIMAGE_NAME="wz-gui-linux-${ARCH}.AppImage"
APPIMAGE_PATH="$OUT_DIR/$APPIMAGE_NAME"

echo "Checking for appimagetool..."
if command -v appimagetool >/dev/null 2>&1; then
    ARCH="$ARCH" appimagetool "$APP_DIR" "$APPIMAGE_PATH"
    echo "Successfully generated $APPIMAGE_PATH"
else
    echo "appimagetool not found in PATH. Checking if download is needed or create portable tarball..."
    # If in GitHub Actions Linux runner, attempt to download appimagetool with pinned release & checksum verification
    if [ "${CI:-}" = "true" ] && [ "$(uname -s)" = "Linux" ]; then
        APPIMAGETOOL_URL="https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage"
        EXPECTED_SHA256="ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"
        APPIMAGETOOL="$STAGING_DIR/appimagetool"
        curl -fsSL -o "$APPIMAGETOOL" "$APPIMAGETOOL_URL" || true
        if [ -f "$APPIMAGETOOL" ]; then
            ACTUAL_SHA256=$(sha256sum "$APPIMAGETOOL" | awk '{print $1}')
            if [ "$ACTUAL_SHA256" = "$EXPECTED_SHA256" ]; then
                chmod +x "$APPIMAGETOOL"
                APPIMAGE_EXTRACT_AND_RUN=1 ARCH="$ARCH" "$APPIMAGETOOL" "$APP_DIR" "$APPIMAGE_PATH" || true
            else
                echo "Error: appimagetool SHA256 checksum mismatch (got $ACTUAL_SHA256, expected $EXPECTED_SHA256)" >&2
                rm -f "$APPIMAGETOOL"
            fi
        fi
    fi

    if [ ! -f "$APPIMAGE_PATH" ]; then
        echo "Creating portable Linux tarball: $OUT_DIR/wz-gui-linux-${ARCH}.tar.gz"
        tar -czf "$OUT_DIR/wz-gui-linux-${ARCH}.tar.gz" -C "$STAGING_DIR" AppDir
    fi
fi
