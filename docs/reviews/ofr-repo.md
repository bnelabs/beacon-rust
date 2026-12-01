# US repo funding from the Office of Financial Research

BEACON tracks how much secured funding is outstanding in the Fixed Income Clearing Corporation’s delivery-versus-payment market. It keeps the overnight and open category and contracts with an initial term longer than 30 days as distinct series. The balance outstanding and the amount traded each day answer different questions. These feeds cover one venue. [OFR market definitions](https://www.financialresearch.gov/short-term-funding-monitor/market-digests/tenor/chart-27/) · [OFR methodology](https://www.financialresearch.gov/data/files/2025-08-Methodology-DVP.pdf)

| Series | Official identifier | Update |
| --- | --- | --- |
| Overnight and open, preliminary | `REPO-DVP_OV_OO-P` | Usually one trading day later |
| Longer than 30 days, preliminary | `REPO-DVP_OV_G30-P` | Usually one trading day later |
| Overnight and open, final | `REPO-DVP_OV_OO-F` | After quarterly review |
| Longer than 30 days, final | `REPO-DVP_OV_G30-F` | After quarterly review |

## Source and date checks

- Request one official identifier and date range at a time. Check both identity fields, preliminary or final status, unadjusted daily frequency, dollar units and the volume category. Convert dollars to billions with the source checksum attached. The initial fetch can cover up to 4,383 calendar days. Later refreshes include at least the preceding 92 days where history is available. [Official API](https://www.financialresearch.gov/short-term-funding-monitor/api-specs/api-full-single/)
- Keep zero amounts and explicit blanks distinct. OFR reports marked dates separately as disclosure edits. The live response returned a marked date with a numeric aggregate as well. BEACON displays the marker as unavailable. A marker outside the requested period does not create a row in the workspace. Reject duplicate aggregate dates and amounts with the wrong units or sign. [Official disclosure rules](https://www.financialresearch.gov/short-term-funding-monitor/documentation/) · [DVP methodology](https://www.financialresearch.gov/data/files/2025-08-Methodology-DVP.pdf)
- The position date identifies the balance. The API gives a series update time, so each row keeps the workspace’s actual receipt and certification times. The final series has its own identifier and later receipt. An identical refresh retains the earlier receipt, and an earlier cutoff preserves the records visible then. A value becomes stale more than seven days after its position date for preliminary feeds and more than 185 days after its position date for final feeds. [Release schedule](https://www.financialresearch.gov/short-term-funding-monitor/datasets/repo/)

A bounded 1 December 2026 check read all four series in under 300 KB. The two preliminary series had 2,137 position dates each, from 7 May 2018 through 27 November 2026. The two final series had 2,034 dates each through 30 June 2026. Both preliminary responses marked one observed date as unavailable. On 17 March 2023 the original response reported USD 1.258 trillion outstanding in the overnight and open category and USD 235.240 billion beyond 30 days. The single-series endpoint allowed direct access from the browser.

The hosted review matched 8,342 records to the original responses, including the two withheld amounts. Refresh preserved each earlier observation and its receipt. Restoring the backup reproduced the saved historical queries byte for byte. The verification keeps the provider's most recent health check separate from the records visible at an earlier cutoff. [Hosted source reconciliation and evidence files](https://github.com/bnelabs/beacon-rust/actions/runs/46614205075)

The exact 0.24.0 arm64 archive fetched both longer-term feeds on the M1 Air. With networking denied, the bundled app reproduced both receipt-time views and verified a backup with both histories. At the preliminary receipt cutoff, the workspace had yet to receive the final history. [Hosted Apple Silicon suite and archive](https://github.com/bnelabs/beacon-rust/actions/runs/46612973007)

The browser refreshed all four official feeds and reopened them offline in iPhone WebKit and Android Chromium profiles. The public WebAssembly engine verified the Mac backup and reproduced both longer-term views at the original receipt times. The Mac then restored a new backup created by that WebAssembly engine and returned the same two views byte for byte, with networking denied throughout the round trip. [Browser checks and deployment](https://github.com/bnelabs/beacon-rust/actions/runs/46614446725)

The deployed phone layout shows the release type first in the selector and rounds dollar amounts in the summary. The browser tests compare the rounded summary and the exact values in the table with the source. [Phone layout verification](https://github.com/bnelabs/beacon-rust/actions/runs/46615930899)

## Use in a forecast review

This is monitoring data. For prospective model testing, keep each preliminary reading that was certified by the cutoff. Final releases are useful for later checks, with their own publication delay. A current response can show historic positions and corrections to those positions. It establishes the time BEACON received that copy. Compare any candidate model on the same later sessions as the existing funding methods, and publish missing-date counts and missed episodes. [Forecast acceptance rules](forecast-evidence.md#before-fitting-a-new-model)

OFR began publishing daily preliminary repo series on 9 September 2020 and published its first final series on 30 June 2021. Both dates are later than the first position dates in the current download. Treat the September 2019 and March 2020 cases as retrospective checks for these features. A candidate for a later study is the change in the overnight-to-over-30-day balance ratio. It compares those two maturity groups. The share of total repo would also need balances for the intervening maturities. [OFR publication history](https://www.financialresearch.gov/short-term-funding-monitor/documentation/) · [Maturity groups](https://www.financialresearch.gov/short-term-funding-monitor/market-digests/tenor/chart-27/)
