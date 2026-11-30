#!/usr/bin/env bash
set -euo pipefail

binary="${1:?Usage: bundle-macos.sh RELEASE_BINARY OUTPUT_DIR}"
output_dir="${2:?Usage: bundle-macos.sh RELEASE_BINARY OUTPUT_DIR}"
app="$output_dir/BEACON.app"
architecture="${BEACON_BUNDLE_ARCH:-arm64}"
zip="BEACON-macos-$architecture.zip"
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
sign_identity="${BEACON_MACOS_SIGN_IDENTITY:-}"
notary_profile="${BEACON_MACOS_NOTARY_PROFILE:-}"

if [[ -n "$sign_identity" || -n "$notary_profile" ]]; then
    : "${sign_identity:?Set the organization's Developer ID Application identity.}"
    : "${notary_profile:?Set the runner keychain's notarization profile.}"
fi

case "$architecture" in arm64|x86_64) ;; *) exit 1 ;; esac
test "$(lipo -archs "$binary")" = "$architecture"
version_binary="$binary"
if [[ "$(uname -m)" != "$architecture" ]]; then
    version_binary="${BEACON_VERSION_BINARY:?Supply the host executable from the same build.}"
    test "$(lipo -archs "$version_binary")" = "$(uname -m)"
fi
app_version="$("$version_binary" --version)"
if [[ ! "$app_version" =~ ^beacon[[:space:]]((0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*))([-+][A-Za-z0-9.+-]+)?$ ]]; then
    printf '%s\n' "Could not read the BEACON version from the executable." >&2
    exit 1
fi
release_version="${BASH_REMATCH[1]}"
build_number="${BEACON_BUILD_NUMBER:-${GITHUB_RUN_NUMBER:-1}}"
if [[ ! "$build_number" =~ ^[1-9][0-9]*$ ]]; then
    printf '%s\n' "The macOS build number must be a positive integer." >&2
    exit 1
fi
plutil -lint "$script_dir/../packaging/Info.plist"
mkdir -p "$output_dir"
mkdir "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "$binary" "$app/Contents/MacOS/beacon"
info="$app/Contents/Info.plist"
install -m 644 "$script_dir/../packaging/Info.plist" "$info"
plutil -insert CFBundleShortVersionString -string "$release_version" "$info"
plutil -insert CFBundleVersion -string "$build_number" "$info"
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
if [[ -n "$sign_identity" ]]; then
    codesign --force --options runtime --timestamp --sign "$sign_identity" "$app"
else
    codesign --force --sign - "$app"
fi
codesign --verify --strict "$app"
if [[ -n "$notary_profile" ]]; then
    submission="$icon_workspace/notarization.zip"
    reply="$icon_workspace/notarization.json"
    ditto -c -k --sequesterRsrc --keepParent "$app" "$submission"
    xcrun notarytool submit "$submission" --keychain-profile "$notary_profile" \
        --wait --timeout 20m --output-format json > "$reply"
    status="$(plutil -extract status raw -o - "$reply")"
    if [[ "$status" != Accepted ]]; then
        printf '%s\n' "Apple notarization returned $status." >&2
        exit 1
    fi
    xcrun stapler staple "$app"
    xcrun stapler validate "$app"
    codesign --verify --strict "$app"
    spctl --assess --type execute "$app"
fi
(
    cd "$output_dir"
    ditto -c -k --sequesterRsrc --keepParent BEACON.app "$zip"
    shasum -a 256 "$zip" > SHA256SUMS.txt
)
