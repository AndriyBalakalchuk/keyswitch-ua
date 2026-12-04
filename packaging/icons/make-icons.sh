#!/usr/bin/env bash
# Regenerates every raster icon from the SVG sources in resources/. Runs on macOS only (AppKit reads the SVG, iconutil
# packs the .icns). The results are committed, so a build never needs this script:
#   packaging/macos/AppIcon.icns          the application icon of KeySwitch.app (Finder, Dock, Launchpad)
#   packaging/windows/keyswitch.ico       the icon of KeySwitch.exe, its installer and shortcuts
#   crates/ks-mac/resources/tray@2x.png   the menu bar icon (a template image: macOS tints it for light and dark bars)
#
# Usage: packaging/icons/make-icons.sh
set -euo pipefail

project_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
render="$project_dir/packaging/icons/render-svg.swift"
app_svg="$project_dir/resources/keyswitch.svg"
tray_svg="$project_dir/resources/keyswitch-tray.svg"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

if [[ "$(uname -s)" != "Darwin" ]]; then
    printf 'This script runs on macOS only.\n' >&2
    exit 1
fi

png() { swift "$render" "$1" "$2" "$3"; }

# macOS: the ten sizes iconutil expects.
iconset="$work/AppIcon.iconset"
mkdir -p "$iconset"
for side in 16 32 128 256 512; do
    png "$app_svg" "$iconset/icon_${side}x${side}.png" "$side"
    png "$app_svg" "$iconset/icon_${side}x${side}@2x.png" "$((side * 2))"
done
mkdir -p "$project_dir/packaging/macos"
iconutil -c icns "$iconset" -o "$project_dir/packaging/macos/AppIcon.icns"

# Windows: one .ico with PNG images, the format Windows Vista and later read.
ico_sizes=(16 20 24 32 40 48 64 256)
for side in "${ico_sizes[@]}"; do
    png "$app_svg" "$work/ico-$side.png" "$side"
done
python3 - "$project_dir/packaging/windows/keyswitch.ico" "$work" "${ico_sizes[@]}" <<'PY'
import struct, sys, pathlib
out, work, sizes = sys.argv[1], pathlib.Path(sys.argv[2]), [int(s) for s in sys.argv[3:]]
images = [(side, (work / f"ico-{side}.png").read_bytes()) for side in sizes]
header = struct.pack("<HHH", 0, 1, len(images))
offset = 6 + 16 * len(images)
entries, blobs = b"", b""
for side, data in images:
    byte = 0 if side >= 256 else side
    entries += struct.pack("<BBBBHHII", byte, byte, 0, 0, 1, 32, len(data), offset)
    blobs += data
    offset += len(data)
pathlib.Path(out).write_bytes(header + entries + blobs)
PY

# The menu bar icon: 18 pt, drawn at 36 px for Retina screens.
mkdir -p "$project_dir/crates/ks-mac/resources"
png "$tray_svg" "$project_dir/crates/ks-mac/resources/tray@2x.png" 36

printf 'Icons written:\n  %s\n  %s\n  %s\n' \
    "packaging/macos/AppIcon.icns" "packaging/windows/keyswitch.ico" "crates/ks-mac/resources/tray@2x.png"
