#!/usr/bin/env bash
set -euo pipefail

# Build Debian/Ubuntu .deb package for WzComparerR2 (wz-gui & wzd CLI)
# Usage: ./packaging/linux/build-deb.sh <path-to-wz-gui-binary> <output-dir> [arch] [path-to-wzd-binary]

GUI_BIN="${1:-target/release/wz-gui}"
OUT_DIR="${2:-dist}"
ARCH_INPUT="${3:-x86_64}"
CLI_BIN="${4:-target/release/wzd}"

if [ ! -f "$GUI_BIN" ]; then
    echo "Error: wz-gui binary not found at $GUI_BIN"
    exit 1
fi

# Map architecture to Debian standard
case "$ARCH_INPUT" in
    x86_64|amd64)
        DEB_ARCH="amd64"
        ;;
    aarch64|arm64)
        DEB_ARCH="arm64"
        ;;
    *)
        DEB_ARCH="$ARCH_INPUT"
        ;;
esac

VERSION="1.0.0"
PACKAGE_NAME="wz-comparerr2"
DEB_NAME="${PACKAGE_NAME}_${VERSION}_${DEB_ARCH}.deb"

mkdir -p "$OUT_DIR"
STAGING_DIR=$(mktemp -d -t wzd-deb-XXXXXX)
trap 'rm -rf "$STAGING_DIR"' EXIT

PKG_ROOT="$STAGING_DIR/${PACKAGE_NAME}_${VERSION}_${DEB_ARCH}"
mkdir -p "$PKG_ROOT/DEBIAN"
mkdir -p "$PKG_ROOT/usr/bin"
mkdir -p "$PKG_ROOT/usr/share/applications"
mkdir -p "$PKG_ROOT/usr/share/icons/hicolor/256x256/apps"

# 1. Install binaries
cp "$GUI_BIN" "$PKG_ROOT/usr/bin/wz-gui"
chmod 755 "$PKG_ROOT/usr/bin/wz-gui"

if [ -f "$CLI_BIN" ]; then
    cp "$CLI_BIN" "$PKG_ROOT/usr/bin/wzd"
    chmod 755 "$PKG_ROOT/usr/bin/wzd"
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# 2. Desktop entry and icons
if [ -f "$SCRIPT_DIR/wz-gui.desktop" ]; then
    cp "$SCRIPT_DIR/wz-gui.desktop" "$PKG_ROOT/usr/share/applications/wz-gui.desktop"
    chmod 644 "$PKG_ROOT/usr/share/applications/wz-gui.desktop"
fi

if [ -f "$SCRIPT_DIR/wz-gui.png" ]; then
    cp "$SCRIPT_DIR/wz-gui.png" "$PKG_ROOT/usr/share/icons/hicolor/256x256/apps/wz-gui.png"
    chmod 644 "$PKG_ROOT/usr/share/icons/hicolor/256x256/apps/wz-gui.png"
else
    # Create minimal 1x1 png as fallback placeholder
    printf '\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x06\x00\x00\x00\x1f\x15c4\x00\x00\x00\nIDATx\x9cc\x00\x01\x00\x00\x05\x00\x01\r\n-\xb4\x00\x00\x00\x00IEND\xaeB`\x82' > "$PKG_ROOT/usr/share/icons/hicolor/256x256/apps/wz-gui.png"
    chmod 644 "$PKG_ROOT/usr/share/icons/hicolor/256x256/apps/wz-gui.png"
fi

# 3. Debian control file
cat <<EOF > "$PKG_ROOT/DEBIAN/control"
Package: ${PACKAGE_NAME}
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${DEB_ARCH}
Maintainer: WzComparerR2 Developers <dev@wzcomparerr2.local>
Description: MapleStory WZ file reader, simulator and dumper suite
 High-performance cross-platform WZ reader, avatar simulator,
 map world renderer, Spine 2D player, and patch engine written in pure Rust.
EOF
chmod 644 "$PKG_ROOT/DEBIAN/control"

# 4. Build .deb
DEB_PATH="$OUT_DIR/$DEB_NAME"
if command -v dpkg-deb >/dev/null 2>&1; then
    dpkg-deb --build "$PKG_ROOT" "$DEB_PATH"
    echo "Successfully generated $DEB_PATH"
else
    echo "dpkg-deb not found in PATH. Creating Debian rootfs tarball fallback: $OUT_DIR/${PACKAGE_NAME}_${VERSION}_${DEB_ARCH}.tar.gz"
    tar -czf "$OUT_DIR/${PACKAGE_NAME}_${VERSION}_${DEB_ARCH}.tar.gz" -C "$PKG_ROOT" .
fi
