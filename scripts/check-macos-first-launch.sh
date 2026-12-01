#!/usr/bin/env bash
set -euo pipefail

bundle="${1:?Supply an absolute path to a fresh BEACON.app.}"
output="${2:?Supply a new path for the offline result.}"
binary="$bundle/Contents/MacOS/beacon"
workspace="$HOME/Library/Application Support/BEACON/beacon.redb"
launchctl print "gui/$(id -u)" > /dev/null
test ! -e "$(dirname "$workspace")"

find_app() {
    ps -axo pid=,comm= | awk -v binary="$binary" '$0 ~ /beacon$/ {
        id=$1; sub(/^[[:space:]]*[0-9]+[[:space:]]+/, ""); if ($0==binary) print id
    }'
}
close_app() {
    local app_pid
    app_pid="$(find_app)"
    if [[ "$app_pid" =~ ^[0-9]+$ ]] && kill -0 "$app_pid" 2>/dev/null; then
        kill -TERM "$app_pid"
    fi
}
trap close_app EXIT
open -n -a "$bundle"
for (( attempt = 0; attempt < 30; attempt++ )); do
    app_pid="$(find_app)"
    if [[ -n "$app_pid" && -s "$workspace" ]]; then break; fi
    sleep 1
done
[[ "$app_pid" =~ ^[0-9]+$ ]]
kill -0 "$app_pid"
test -s "$workspace"
close_app
for (( attempt = 0; attempt < 10; attempt++ )); do
    if ! kill -0 "$app_pid" 2>/dev/null; then break; fi
    sleep 1
done
! kill -0 "$app_pid" 2>/dev/null

profile='(version 1)(allow default)(deny network*)'
sandbox-exec -p "$profile" "$binary" list | jq -e 'length == 0'
sandbox-exec -p "$profile" "$binary" demo --cutoff 2025-01-06 --output "$output" \
    | jq -e '.result.total_shortfall == 14 and .result.residual_max_abs == 0'
sandbox-exec -p "$profile" "$binary" replay "$output/result.json" | jq -e '.result.total_shortfall == 14'
