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
mkdir -p "$app/Contents/MacOS"
install -m 755 "$binary" "$app/Contents/MacOS/beacon"
install -m 644 "$script_dir/../packaging/Info.plist" "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
(
    cd "$output_dir"
    ditto -c -k --sequesterRsrc --keepParent BEACON.app "$zip"
    shasum -a 256 "$zip" > SHA256SUMS.txt
)
