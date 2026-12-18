#!/usr/bin/env bash
# Build an AppImage from a staged Linux package directory.
# Needs appimagetool on PATH (downloaded by CI).
set -euo pipefail
stage="$1"; version="$2"; arch="$3"; out="$4"; tool="$5"
appdir="$(mktemp -d)"
trap 'rm -rf "$appdir"' EXIT
install -d "$appdir/usr/bin" "$appdir/usr/share/icons/hicolor/256x256/apps"
install -m 0755 "$stage/pinsight" "$appdir/usr/bin/pinsight"
install -m 0644 "$stage/assets/icon.png" "$appdir/usr/share/icons/hicolor/256x256/apps/pinsight.png"
# appimagetool resolves the desktop file's `Icon=pinsight` against the AppDir
# ROOT, not the hicolor tree — without a root-level pinsight.png it aborts with
# "pinsight{.png,.svg,.xpm} defined in desktop file but not found". Keep both:
# root for the tool, hicolor for desktop integration.
install -m 0644 "$stage/assets/icon.png" "$appdir/pinsight.png"
cat > "$appdir/pinsight.desktop" <<'DESK'
[Desktop Entry]
Type=Application
Name=PinSight
Comment=Native screenshot, annotate, pin and record tool
Exec=pinsight
Icon=pinsight
Categories=Utility;Graphics;
Terminal=false
DESK
cp "$appdir/pinsight.desktop" "$appdir/.DirIcon" 2>/dev/null || true
ln -sf "usr/share/icons/hicolor/256x256/apps/pinsight.png" "$appdir/.DirIcon"
# APPIMAGE_TOOL_RUNNER lets arm64 CI run the x86_64 appimagetool via qemu.
runner="${APPIMAGE_TOOL_RUNNER:-}"
$runner "$tool" "$appdir" "$out"
echo "built $out"
