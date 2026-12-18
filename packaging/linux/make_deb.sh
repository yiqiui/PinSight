#!/usr/bin/env bash
# Build a .deb from a staged Linux package directory.
# Usage: make_deb.sh <stage-dir> <version> <arch: amd64|arm64> <output.deb>
set -euo pipefail
stage="$1"; version="$2"; arch="$3"; out="$4"
name="pinsight"
pkgroot="$(mktemp -d)"
trap 'rm -rf "$pkgroot"' EXIT
install -d "$pkgroot/DEBIAN" "$pkgroot/usr/bin" "$pkgroot/usr/share/applications" "$pkgroot/usr/share/icons/hicolor/256x256/apps" "$pkgroot/usr/share/pinsight"
install -m 0755 "$stage/pinsight" "$pkgroot/usr/bin/pinsight"
install -m 0644 "$stage/../assets/icon.png" "$pkgroot/usr/share/icons/hicolor/256x256/apps/pinsight.png" 2>/dev/null || install -m 0644 "$stage/assets/icon.png" "$pkgroot/usr/share/icons/hicolor/256x256/apps/pinsight.png"
cat > "$pkgroot/usr/share/applications/pinsight.desktop" <<'DESK'
[Desktop Entry]
Type=Application
Name=PinSight
Comment=Native screenshot, annotate, pin and record tool
Exec=pinsight
Icon=pinsight
Categories=Utility;Graphics;
Terminal=false
DESK
cat > "$pkgroot/DEBIAN/control" <<CTRL
Package: ${name}
Version: ${version}
Section: utils
Priority: optional
Architecture: ${arch}
Maintainer: PinSight contributors <pinsight@example.invalid>
Description: Native screenshot, annotate, pin, long-capture and recording tool.
 PinSight is a fast, native desktop screenshot workbench with annotation,
 pinboard, OCR, recording and an MCP server. No WebView.
CTRL
dpkg-deb --root-owner-group --build "$pkgroot" "$out"
echo "built $out"
