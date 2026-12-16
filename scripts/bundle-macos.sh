#!/usr/bin/env bash
# Builds target/release/Visr.app, signed ad hoc so it runs on this Mac without a developer ID.
# Usage: bundle-macos.sh [version] [binary]. The version defaults to the workspace's.
# Pass a binary (like a universal one from lipo) to bundle it instead of building this Mac's own;
# a binary can only be passed after a version.
# The licenses of Visr, its fonts and its icons go in Contents/Resources/licenses.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
pkgid="$(cargo pkgid -p visr --manifest-path "$root/Cargo.toml")"
version="${1:-${pkgid##*[#@]}}"
binary="${2:-$root/target/release/visr}"
app="$root/target/release/Visr.app"

if [ -z "${2:-}" ]; then
  cargo build --release -p visr --manifest-path "$root/Cargo.toml"
fi

rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp "$binary" "$app/Contents/MacOS/visr"
chmod +x "$app/Contents/MacOS/visr"
sed "s/VERSION/$version/g" "$root/packaging/macos/Info.plist" > "$app/Contents/Info.plist"

"$root/scripts/licenses.sh" "$app/Contents/Resources"

# The app icon is built from packaging/icon.png (1024 px, square and opaque) at every bundle, so
# no .icns is kept. macOS 26 clips a full square to its own icon shape; a pre-rounded or
# transparent icon would be shrunk into a gray tile instead.
iconset="$(mktemp -d)/Visr.iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" "$root/packaging/icon.png" --out "$iconset/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z "$double" "$double" "$root/packaging/icon.png" --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Visr.icns"
rm -rf "$(dirname "$iconset")"

codesign --force --sign - "$app"

echo "$app"
