#!/usr/bin/env bash
set -euo pipefail

app="${1:?Supply the path to BEACON.app.}"
identity="${2:?Supply a Developer ID Application identity.}"
profile="${3:?Supply a notarization profile.}"
keychain="${4:-}"
if [[ -n "$keychain" ]]; then
    set -- --keychain "$keychain"
else
    set --
fi

umask 022
stage="$(mktemp -d -t beacon-notary)"
trap 'rm -f -- "$stage/app.zip" "$stage/reply.json" "$stage/log.json"; rmdir "$stage"' EXIT

if ! codesign --force --options runtime --timestamp "$@" --sign "$identity" "$app" >/dev/null 2>&1; then
    printf '%s\n' 'Developer ID signing failed. Check the certificate chain, private key and timestamp service.' >&2
    exit 1
fi
codesign --verify --strict "$app"
ditto -c -k --sequesterRsrc --keepParent "$app" "$stage/app.zip"
if ! xcrun notarytool submit "$stage/app.zip" --keychain-profile "$profile" "$@" \
    --wait --timeout 20m --output-format json > "$stage/reply.json" 2>/dev/null; then
    printf '%s\n' 'The Apple notarization request did not finish. Check the team key and the notary service.' >&2
    exit 1
fi

status="$(plutil -extract status raw -o - "$stage/reply.json")"
submission="$(plutil -extract id raw -o - "$stage/reply.json")"
[[ "$submission" =~ ^[0-9A-Fa-f-]{36}$ ]]
if ! xcrun notarytool log "$submission" "$stage/log.json" --keychain-profile "$profile" "$@" >/dev/null 2>&1; then
    printf '%s\n' 'Could not retrieve the Apple notarization report.' >&2
    exit 1
fi
errors="$(jq '[.issues[]? | select(.severity == "error")] | length' "$stage/log.json")"
warnings="$(jq '[.issues[]? | select(.severity == "warning")] | length' "$stage/log.json")"
printf 'Apple notarization report has %s errors and %s warnings.\n' "$errors" "$warnings"
if [[ "$status" != Accepted || "$errors" != 0 ]]; then
    printf '%s\n' 'Apple did not accept the app. The team can see the report through its Apple account.' >&2
    exit 1
fi

xcrun stapler staple -q "$app"
xcrun stapler validate -q "$app"
codesign --verify --strict "$app"
syspolicy_check distribution "$app"
