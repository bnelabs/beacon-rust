#!/usr/bin/env bash
set -euo pipefail

source_dir="${1:?Supply the verified Apple Silicon build files.}"
destination="${2:?Supply a new folder for the signed release.}"
version="${3:?Supply the release version.}"
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

missing=0
for field in APPLE_SIGNING_CERTIFICATE APPLE_SIGNING_PASSWORD APPLE_SIGNING_ORGANIZATION \
    APPLE_TEAM_ID APPLE_NOTARY_KEY APPLE_NOTARY_KEY_ID APPLE_NOTARY_ISSUER; do
    if [[ -z "${!field:-}" ]]; then
        printf 'Configure %s in the macos-distribution environment.\n' "$field" >&2
        missing=1
    fi
done
test "$missing" = 0
[[ "$APPLE_TEAM_ID" =~ ^[A-Z0-9]{10}$ && "$APPLE_NOTARY_KEY_ID" =~ ^[A-Za-z0-9]{10,}$ ]]
[[ "$APPLE_NOTARY_ISSUER" =~ ^[0-9A-Fa-f-]{36}$ ]]

stage="$(mktemp -d -t beacon-signing)"
keychain="$stage/signing.keychain-db"
cleanup() {
    if [[ -f "$keychain" ]]; then security delete-keychain "$keychain" >/dev/null 2>&1 || true; fi
    rm -r -- "$stage"
}
trap cleanup EXIT
umask 077

# Restore the exact artifact that passed CI. The archived app is never run with signing secrets available.
(
    cd "$source_dir"
    shasum -a 256 -c SHA256SUMS.txt
    ditto -x -k BEACON-macos-arm64.zip "$stage/app"
)
app="$stage/app/BEACON.app"
"$script_dir/verify-macos-app.sh" "$app" "$version" preview

printf '%s' "$APPLE_SIGNING_CERTIFICATE" | base64 -D > "$stage/identity.p12"
printf '%s' "$APPLE_NOTARY_KEY" > "$stage/notary.p8"
password="$(openssl rand -hex 32)"
if ! {
    security create-keychain -p "$password" "$keychain" &&
    security unlock-keychain -p "$password" "$keychain" &&
    security set-keychain-settings -lut 1800 "$keychain" &&
    security import "$stage/identity.p12" -P "$APPLE_SIGNING_PASSWORD" -f pkcs12 -k "$keychain" -T /usr/bin/codesign &&
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain"
} >/dev/null 2>&1; then
    printf '%s\n' 'Could not import and unlock the signing identity on the runner.' >&2
    exit 1
fi

identity="$(security find-identity -v -p codesigning "$keychain" 2>/dev/null | awk -F '"' '
    $2 == "Developer ID Application: " ENVIRON["APPLE_SIGNING_ORGANIZATION"] " (" ENVIRON["APPLE_TEAM_ID"] ")" {
        split($1, fields, ")"); gsub(/[[:space:]]/, "", fields[2]); print fields[2]
    }')"
if [[ ! "$identity" =~ ^[0-9A-F]{40}$ ]]; then
    printf '%s\n' 'Expected one valid Developer ID Application identity for the configured organization and team.' >&2
    exit 1
fi
profile=beacon-notary
if ! xcrun notarytool store-credentials "$profile" --keychain "$keychain" \
    --key "$stage/notary.p8" --key-id "$APPLE_NOTARY_KEY_ID" --issuer "$APPLE_NOTARY_ISSUER" >/dev/null 2>&1; then
    printf '%s\n' 'Apple could not validate the organization team key for notarization.' >&2
    exit 1
fi
rm -- "$stage/identity.p12" "$stage/notary.p8"
unset APPLE_SIGNING_CERTIFICATE APPLE_SIGNING_PASSWORD APPLE_NOTARY_KEY
"$script_dir/notarize-macos-app.sh" "$app" "$identity" "$profile" "$keychain"

umask 022
mkdir "$destination"
ditto -c -k --sequesterRsrc --keepParent "$app" "$destination/BEACON-macos-arm64.zip"
install -m 644 "$source_dir/BIS-March-2023-study.zip" "$destination/BIS-March-2023-study.zip"
(
    cd "$destination"
    shasum -a 256 BEACON-macos-arm64.zip BIS-March-2023-study.zip > SHA256SUMS.txt
)
