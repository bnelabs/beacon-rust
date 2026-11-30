# Monitoring

Open **Monitoring** and select **Refresh sources** to fetch from the configured providers. The native app opens the last verified records from its local store. It contacts a provider during an explicit refresh. If a provider fails or changes its metadata, the card shows the failed check and keeps the prior verified data.

A card shows its latest available value, units, period, and freshness. **Series details** shows source and terms, the full series identity, observations and revision numbers, the certificate, and a local threshold rule. Enter an exact UTC cutoff to inspect an earlier vintage. Provider checks show the latest connection attempt alongside the historical view. A rule is evaluated when the latest visible record has a value within the freshness window.

## Pinned feeds

| Feed | Contract | Unit | Freshness window |
| --- | --- | --- | --- |
| `fred-rrp` | `RRPONTSYD`, daily and unadjusted | Billions of US dollars | 7 calendar days |
| `ecb-estr` | `EST.B.EU000A2X2A25.WT`, business day | Percent | 7 calendar days |
| `bis-credit-ratio` | `BIS:WS_CREDIT_GAP(1.0)/Q.US.P.A.A`, quarterly | Percent of GDP | 240 calendar days |
| `bis-credit-gap` | `BIS:WS_CREDIT_GAP(1.0)/Q.US.P.A.C`, quarterly | Percentage points | 240 calendar days |

The freshness windows are explicit review rules. They measure age from the latest visible period with a value. The provider publication time is unknown for these response formats. BEACON records the local first-seen and certification times. Discovery starts with 45 days for daily series and 730 days for BIS. Incremental refresh overlaps recent periods to capture revisions, up to the same bounds. Exact source identification, unit and multiplier checks occur before a response can change the cache.

**FRED API key** in the desktop sidebar saves the key to macOS Keychain. The CLI can also use an existing `FRED_API_KEY` environment variable. Each FRED refresh fetches the series metadata and then the untransformed observations. The current volume contract is in billions of US dollars. [FRED series](https://fred.stlouisfed.org/series/RRPONTSYD) · [FRED API keys](https://fred.stlouisfed.org/docs/api/api_key.html) · [FRED terms](https://fred.stlouisfed.org/legal/terms/)

ECB and BIS use fixed, unauthenticated HTTPS endpoints. BEACON checks the identity and unit codes in their CSV rows and certifies public observations. The BIS ratio and gap stay separate even for the same country and quarter. The bundled fixtures follow the provider schemas and contain synthetic values. [ECB series](https://data.ecb.europa.eu/data/datasets/EST/EST.B.EU000A2X2A25.WT) · [BIS ratio](https://data.bis.org/topics/CREDIT_GAPS/BIS%2CWS_CREDIT_GAP%2C1.0/Q.US.P.A.A) · [BIS gap](https://data.bis.org/topics/CREDIT_GAPS/BIS%2CWS_CREDIT_GAP%2C1.0/Q.US.P.A.C)

## CLI

```sh
beacon monitor status
beacon monitor refresh --feed ecb-estr
beacon monitor status --feed ecb-estr --cutoff 2026-11-30
beacon monitor threshold ecb-estr --above 3
beacon monitor threshold ecb-estr --clear
```
