#!/usr/bin/env bash
set -euo pipefail

binary="${1:?Usage: bundle-macos.sh RELEASE_BINARY OUTPUT_DIR}"
output_dir="${2:?Usage: bundle-macos.sh RELEASE_BINARY OUTPUT_DIR}"
app="$output_dir/BEACON.app"
zip="BEACON-macos-arm64.zip"
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

test "$(uname -m)" = arm64
test "$(lipo -archs "$binary")" = arm64
plutil -lint "$script_dir/../packaging/Info.plist"
mkdir -p "$output_dir"
mkdir "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "$binary" "$app/Contents/MacOS/beacon"
install -m 644 "$script_dir/../packaging/Info.plist" "$app/Contents/Info.plist"
icon_workspace="$(mktemp -d -t beacon-icon)"
trap 'rm -r -- "$icon_workspace"' EXIT
icon_set="$icon_workspace/BEACON.iconset"
mark="$script_dir/../assets/beacon-mark.png"
mkdir "$icon_set"
for size in 16 32 128 256 512; do
    double_size=$((size * 2))
    filename=$(printf 'icon_%sx%s' "$size" "$size")
    sips -z "$size" "$size" "$mark" --out "$icon_set/$filename.png" >/dev/null
    sips -z "$double_size" "$double_size" "$mark" --out "$icon_set/${filename}@2x.png" >/dev/null
done
iconutil -c icns -o "$app/Contents/Resources/BEACON.icns" "$icon_set"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
(
    cd "$output_dir"
    ditto -c -k --sequesterRsrc --keepParent BEACON.app "$zip"
    shasum -a 256 "$zip" > SHA256SUMS.txt
)
