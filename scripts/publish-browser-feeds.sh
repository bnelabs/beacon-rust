#!/usr/bin/env bash
set -euo pipefail

out="${1:?Provide the Pages output directory}"
scratch="$(mktemp -d)"
trap 'rm -r -- "$scratch"' EXIT
mkdir -p "$out"
export LC_ALL=C

download() {
  curl --fail --silent --show-error --proto '=https' --max-redirs 0 \
    --connect-timeout 5 --max-time 15 --retry 1 --retry-max-time 25 "$@"
}

publish() {
  local id="$1" from="$2" through="$3"
  shift 3
  local payload="$scratch/$id.payload" envelope="$scratch/$id.json"
  if download --max-filesize 524288 --output "$payload" "$@" && [[ -s "$payload" ]]; then
    local retrieved checksum
    retrieved="$(date -u '+%Y-%m-%dT%H:%M:%SZ')"
    checksum="$(sha256sum "$payload" | cut -d ' ' -f 1)"
    jq -n --arg id "$id" --arg retrieved "$retrieved" --arg sum "$checksum" \
      --arg from "$from" --arg through "$through" --rawfile payload "$payload" \
      '{schema_version: 1, id: $id, retrieved_at: $retrieved, sha256: $sum, payload: $payload,
        window: (if $from == "" then null else {from: $from, through: $through} end)}' > "$envelope"
    if node web/tests/published.mjs "$id" "$envelope"; then
      cp "$envelope" "$out/$id.json"
      return
    fi
  fi
  local current="https://bnelabs.github.io/beacon-rust/public-feeds/$id.json"
  if download --max-filesize 1048576 -o "$envelope" "$current" && node web/tests/published.mjs "$id" "$envelope"; then
    cp "$envelope" "$out/$id.json"
    printf '::warning title=Official source did not refresh::Reusing the last verified %s copy.\n' "$id"
  else
    printf '::warning title=Official source unavailable::No verified browser copy for %s. Saved workspace data remains available.\n' "$id"
  fi
}

bank='https://www.bankofengland.co.uk/boeapps/database/_iadb-fromshowcolumns.asp'
through="$(date -u '+%F')"
from="$(date -u -d "$through - 45 days" '+%F')"
date_from="$(date -u -d "$from" '+%d/%b/%Y')"
date_through="$(date -u -d "$through" '+%d/%b/%Y')"

boe() {
  publish "$1" "$from" "$through" --get "$bank" \
    --data-urlencode 'csv.x=yes' --data-urlencode "Datefrom=$date_from" \
    --data-urlencode "Dateto=$date_through" --data-urlencode "SeriesCodes=$2" \
    --data-urlencode 'CSVF=TN' --data-urlencode 'UsingCodes=Y' --data-urlencode 'VPD=Y'
}

if (( $# > 1 )) && [[ "$2" == sterling ]]; then
  from='2018-04-23'
  date_from='23/Apr/2018'
  boe sterling-funding 'IUDSOIA,IUDZLS6,IUDZLS7,IUDZLS8,IUDZLS9,IUDZLT2,IUDBEDR'
  test -s "$out/sterling-funding.json"
  exit
fi

boe boe-bank-rate IUDBEDR
boe boe-sonia IUDSOIA
publish fed-monetary-policy '' '' -H 'Accept: application/rss+xml, application/xml, text/xml' \
  https://www.federalreserve.gov/feeds/press_monetary.xml

imf_from="$(date -u -d "$through - 3660 days" '+%F')"
publish imf-us-household-debt "$imf_from" "$through" -H 'Accept: application/json' \
  https://www.imf.org/external/datamapper/api/v2/HH_ALL
