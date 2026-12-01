#!/usr/bin/env bash
set -euo pipefail

destination=$1
mkdir -p "$(dirname "$destination")"
original="${RUNNER_TEMP:?}/bea-gdp-gdi.xlsx"
previous="${RUNNER_TEMP:?}/bea-gdp-gdi.json"
if curl --fail --silent --show-error --max-time 15 --max-filesize 524288 \
  'https://apps.bea.gov/national/xls/gdp-gdi-vintage-history.xlsx' --output "$original" \
  && node scripts/publish-bea.mjs xlsx "$original" "$destination"; then
  if [[ "${REVIEW_BEA:-false}" == true ]]; then
    node web/tests/bea-review.mjs "$original" "$destination"
    printf 'BEACON_TEST_BEA_XLSX=%s\n' "$original" >> "$GITHUB_ENV"
  fi
  exit 0
fi

if [[ "${REVIEW_BEA:-false}" == true ]]; then
  exit 1
fi

if curl --fail --silent --show-error --max-time 12 --max-filesize 8388608 \
  'https://bnelabs.github.io/beacon-rust/public-feeds/bea-gdp-gdi.json' --output "$previous" \
  && node scripts/publish-bea.mjs json "$previous" "$destination"; then
  printf '%s\n' 'Reused the checked public workbook copy with its original read time.'
else
  printf '%s\n' 'The hosted BEA copy is unavailable. Import the workbook from a file.'
fi
