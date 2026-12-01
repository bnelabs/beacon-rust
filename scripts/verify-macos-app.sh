#!/usr/bin/env bash
set -euo pipefail

app="${1:?Supply the path to BEACON.app.}"
version="${2:?Supply the release version.}"
mode="${3:?Choose preview or distribution.}"
info="$app/Contents/Info.plist"
binary="$app/Contents/MacOS/beacon"

case "$mode" in preview|distribution) ;; *) exit 1 ;; esac
test "$(plutil -extract CFBundleIdentifier raw -o - "$info")" = com.bnelabs.beacon-rust
test "$(plutil -extract CFBundleShortVersionString raw -o - "$info")" = "$version"
test "$(lipo -archs "$binary")" = arm64
codesign --verify --strict --deep "$app"
if [[ "$mode" == distribution ]]; then
    requirement='anchor apple generic and identifier "com.bnelabs.beacon-rust" and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists'
    if ! codesign --verify --strict -R "$requirement" "$app" 2>/dev/null; then
        printf '%s\n' 'Apple Developer ID Application signature required.' >&2
        exit 1
    fi
    xcrun stapler validate -q "$app"
    # Mark only this separate extraction. The first-launch check uses a fresh copy of the same ZIP.
    stamp="$(printf '%x' "$(date +%s)")"
    xattr -w com.apple.quarantine "0083;$stamp;BEACONReleaseCheck;" "$app"
    syspolicy_check distribution "$app"
fi
