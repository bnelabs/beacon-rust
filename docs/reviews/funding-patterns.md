# Three-session funding patterns

Can the way several funding signals move over three trading sessions help find stress that a single session misses? This is a historical detection check. A result applies after all of its source observations are available.

## Comparison fixed before evaluation

- Use the published New York Fed and ECB inputs from the daily liquidity review. Keep six US signals and five euro-area signals. The evaluation uses the collection-time history, which can include provider corrections. [Source checks](liquidity-stress.md#source-checks)
- Refit at the start of each scoring month. Work from the same 252 earlier fitting sessions and 60 earlier calibration sessions as the daily detector. Use overlapping three-session patterns within each block. Require three complete observations with no known excluded date between them and no gap greater than four calendar days between neighboring observations. Skip any pattern with incomplete data and leave the date visible in the daily report.
- Keep the last two calibration sessions out of calibration so the first scored pattern cannot share observations with it. Keep fitting and calibration patterns inside their respective windows. Require at least 200 fitting patterns and 45 calibration patterns. Use identical endpoints, dates and fitted scales for the three-session and matched single-session models.
- Use the fitting-period median and median absolute deviation, with the existing minimum scale for each signal. For each method, find the eight closest fitting examples using squared differences. Across those examples, average squared differences over signals and days and take the square root. In calibration, use the 97.5th percentile by nearest rank for each method's alert level. A score must exceed its level to flag.
- Publish the number of scored dates and alerts, the first flagged session in each documented episode, and alert counts in later comparison windows. Compare on dates the two methods can both score. Report missing pattern scores among the dates the regular daily detector can score. Later data must leave scores on earlier dates unchanged.

## Dates and evidence

Collect from 3 April 2018 through 31 October 2026. Check the September 2019 US repo squeeze (16–18 September), the March 2020 dash for cash (16–20 March), and the March 2023 banking episode (13–17 March). Use the period from 1 January 2025 through 31 October 2026 for a later comparison, including 2–16 April 2025 and the US repo pressure period from 24 September through 31 December 2025. The April report describes repo markets functioning through Treasury volatility. Use both markets where they have data and apply the two repo-specific windows only to the United States. [September 2019 review](https://www.federalreserve.gov/econres/notes/feds-notes/what-happened-in-money-markets-in-september-2019-20200227.html) · [March 2020 review](https://www.federalreserve.gov/publications/2020-november-financial-stability-report-borrowing.htm) · [March 2023 review](https://www.ecb.europa.eu/press/financial-stability-publications/fsr/html/ecb.fsr202305~65f8cb74d7.en.html) · [2025 OFR report](https://www.financialresearch.gov/annual-reports/2025-annual-report/) · [2025 New York Fed market operations](https://www.newyorkfed.org/medialibrary/media/markets/omo/omo2025-pdf.pdf)

The large later window contains unlabeled dates. Its alert counts measure how often the methods flagged, and the documented episodes provide case checks. Changing the default detector requires separately dated evidence with more independently identified events and quiet intervals. Advance warnings still follow the separate forecasting review. [Forecast criteria](forecast-evidence.md)

## Results on official history

The hosted WebAssembly check read 30,330 source fields from 43 New York Fed and ECB batches. The paired comparison scored 3,249 of the 3,289 trading dates the standard daily map could score. Collecting the sources took 54.1 seconds. Fitting, scoring and returning the report took 229 ms in the hosted WebAssembly run. Exact replay took 251 ms. The runtime uses a small history for each monthly fit and compares the scores with a separately fitted alert level. [Official data review and WebAssembly build](https://github.com/bnelabs/beacon-rust/actions/runs/46542520889)

| Window | Market | Matched dates | Three-session alerts | Single-session alerts |
| --- | --- | ---: | ---: | ---: |
| Full review | United States | 1,787 of 1,809 | 217 | 204 |
| Full review | Euro area | 1,462 of 1,480 | 146 | 141 |
| Later evaluation | United States | 451 of 457 | 15 | 18 |
| Later evaluation | Euro area | 462 of 468 | 58 | 52 |
| September 2019 repo squeeze | United States | 3 of 3 | 3 | 3 |
| March 2020 dash for cash | United States | 5 of 5 | 5 | 5 |
| March 2020 dash for cash | Euro area | 0 of 0 | — | — |
| March 2023 banking stress | United States | 5 of 5 | 0 | 0 |
| March 2023 banking stress | Euro area | 5 of 5 | 0 | 0 |
| April 2025 comparison | United States | 11 of 11 | 3 | 1 |
| Late-2025 repo pressure | United States | 67 of 67 | 6 | 8 |

Both methods first flagged 16 September 2019 and 16 March 2020. The euro-area data lacked enough earlier observations to score March 2020. In the later US repo pressure window, the single-session model first flagged 25 September 2025. The three-session model first flagged 30 October. In the April comparison the three-session model flagged three days while the single-session model flagged one. The patterns add a view of how conditions developed, with no basis from this review to replace the daily detector. For March 2023, the separate weekly comparison adds dated Federal Reserve borrowing and shows the stress after the borrowing release. [Dated borrowing comparison](weekly-funding-protocol.md)

On 17 September 2019, the map compared 13, 16 and 17 September with 244 earlier patterns. A separate 56 earlier patterns set the alert level. The observed score was 69.6185 against an alert level of 18.8440. The hosted check changed only that day's trading volume in a copy of the data. The score increased to 69.7518 and the earlier fitted alert level stayed at 18.8440. The check also verified that every calibration period ended before the first input date of each score that it governed. [Run and evidence artifact](https://github.com/bnelabs/beacon-rust/actions/runs/46542520889)

## App checks

The published browser app collected US funding data from 3 April 2018 through 20 September 2019 on an M1 Air. It scored 36 dates with both methods and reproduced the historical result after networking was turned off. At 390 pixels wide the layout fit the viewport. The historical monthly research page was checked with the original Philadelphia Fed workbook. Its one-series fit appears under **Technical benchmarks, dates and checksums**. [Published liquidity workbench](https://bnelabs.github.io/beacon-rust/#liquidity) · [Philadelphia Fed workbook source](https://www.philadelphiafed.org/surveys-and-data/real-time-data-research/pcpi)

The new Apple Silicon package verified its signature and replayed every field in the browser export with networking denied. The local assistant returned the same two scores and fitting dates. The package also replayed a report in the earlier single-session format. The M1 Air reached its first usable frame in 378 ms, used 168 MiB of settled idle memory and closed the test window. [Apple Silicon build and tests](https://github.com/bnelabs/beacon-rust/actions/runs/46541979971)

The public 0.12.0 Apple Silicon ZIP matched the tested package byte for byte. Its SHA-256 is `cb751d45bc810feca7262ac44ee923d6a35223bc7bbf993961150f28c5d7a03f`. A separate arm64 runner opened the public download with an empty BEACON account, closed the app and replayed the offline clearing check. [Development download](https://github.com/bnelabs/beacon-rust/releases/tag/v0.12.0) · [Clean-account check](https://github.com/bnelabs/beacon-rust/actions/runs/46543897755)
