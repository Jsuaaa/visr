#!/usr/bin/env bash
# Regenerates packaging/windows/visr.ico from packaging/icon.png (square, 1024 px). Needs
# ImageMagick. The Windows icon fills its canvas with rounded, transparent corners; macOS takes
# packaging/icon.png as it is (see scripts/bundle-macos.sh).
# The .ico is generated: rerun this script instead of editing it.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"

magick "$root/packaging/icon.png" -alpha set \
  \( -size 1024x1024 xc:none -fill white -draw "roundrectangle 0,0,1023,1023,184,184" \) \
  -compose DstIn -composite \
  -define icon:auto-resize=256,64,48,32,24,16 \
  "$root/packaging/windows/visr.ico"
