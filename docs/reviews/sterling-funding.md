# Sterling overnight funding review

## Protocol set before scoring

Add the United Kingdom to the historical funding map using the Bank of England Database. Use the reformed SONIA series from 23 April 2018 through 31 October 2026. The request pins the following daily series. [Series catalogue](https://www.bankofengland.co.uk/statistics/details/further-details-about-wholesale-interbank-sterling-market-data/) · [Benchmark methodology and publication](https://www.bankofengland.co.uk/markets/sonia-benchmark/sonia-key-features-and-policies)

| Input | Series | Unit |
| --- | --- | --- |
| Sterling overnight index average (SONIA) | IUDSOIA | Percent |
| 10th and 25th percentile of transactions by volume | IUDZLS6, IUDZLS7 | Percent |
| 75th and 90th percentile of transactions by volume | IUDZLS8, IUDZLS9 | Percent |
| Nominal transaction volume | IUDZLT2 | GBP millions |
| Bank Rate effective on the date | IUDBEDR | Percent |

Calculate five signals. Use SONIA minus Bank Rate, the difference between the 75th and 25th percentile rates, the extra rate in the upper tail (90th minus 75th), the lower-tail difference (25th minus 10th), and the percentage change in nominal volume from the median of the previous twenty complete sessions. Express rate differences in basis points. Use the existing minimum scales of one basis point for a rate and five percentage points for relative volume. Keep missing data explicit and exclude sessions with missing inputs or crossed percentiles. A report gives the London trading date. The first benchmark publication is the next London business day. The freely available database follows by 10 a.m. on the business day after first publication. The archive can include corrections. Each collection records when BEACON received the data.

Use the same training windows, separate alert-setting windows, tree count, comparison dates and 97.5th percentile rule as the US and euro-area review. Compare the three-session forest, three-session matching and their matched single-session comparison on their common dates. Include the original daily model and its one-spread rule on their own common dates. For each method and window, report dates scored, number of flags and first flagged trading date. Preserve the earlier dated scores when later rows are added. [Existing fitting and comparison rules](funding-isolation-forest.md#comparison-set-before-fitting)

| Dates | Reason for inclusion |
| --- | --- |
| 16–24 March 2020 | Sterling dash for cash through the Bank's activation of the Contingent Term Repo Facility on 24 March. |
| 23–30 September 2022 | Gilt market disruption, including the 28 September intervention. This checks possible spillover into unsecured sterling funding. |
| 13–17 March 2023 | Banking stress window shared with the US and euro-area reviews. |
| 3 July–31 August 2023 | Comparison window from the existing funding review. |
| 1 January 2025–31 October 2026 | Later comparison period. Report frequency of flags on dates without independent event labels. |

The Bank of England reports the March 2020 pressure in government bond and repo markets as well as other funding channels. The 2022 intervention targeted long-dated government bonds. The SONIA data measure unsecured overnight funding. Event coverage is a retrospective check of how the inputs react in that market. An advance-warning claim still requires the sealed later evaluation and event definitions in the forecasting review. [March 2020 evidence](https://www.bankofengland.co.uk/financial-stability-paper/2021/the-role-of-non-bank-financial-intermediaries-in-the-dash-for-cash-in-sterling-markets) · [September 2022 evidence](https://www.bankofengland.co.uk/news/2022/september/bank-of-england-announces-gilt-market-operation) · [Forecast criteria](forecast-evidence.md)

SONIA and/or SONIA Compounded Index data licensed under the Open Government Licence v3.0 and copyright the Governor and Company of the Bank of England. The Bank of England owns the registered Bank of England and SONIA trade marks. [Source terms](https://www.bankofengland.co.uk/legal#bank-of-england-database)

## Source exception confirmed before scoring

In the archive the 10 February 2023 row has a headline SONIA rate of 3.927% and zeros in the volume and percentile fields. The Bank identifies it as a contingency rate, first published on 13 February. BEACON retains the original values and marks the four percentiles and volume unavailable for modelling. The day stays visible as a dated exclusion, including in replay. [Bank of England data note](https://www.bankofengland.co.uk/boeapps/database/fromshowcolumns.asp?CSVF=TT&DAT=RNG&FD=1&FM=Jan&FY=2022&SeriesCodes=IUDSOIA&TD=31&TM=Dec&TY=2023&UsingCodes=Y) · [Bank's stakeholder minutes](https://www.bankofengland.co.uk/minutes/2023/march/sonia-stakeholder-advisory-group-15-march-2023)

## Results on the official history

The frozen response covered 2,155 trading dates and 15,085 source fields. An independent reader checked every field against the Rust report and recalculated all five inputs for every scored day. The Bank's February 2023 fallback was the sole excluded date. It accounts for five unavailable fields. The original CSV measured 106,189 bytes and had SHA-256 `3069e682aef421076ea38931f62e9e683a91024532426d736590e394d486c9a1`. The hosted run took 2,012 ms to fetch, fit and export. The separate replay reproduced the saved report exactly. [Official data and hosted comparison](https://github.com/bnelabs/beacon-rust/actions/runs/46567988063)

| Window | Common dates | Forest flags | Three-session matching | Single-session matching on the same dates |
| --- | ---: | ---: | ---: | ---: |
| All dates | 1,794 | 187 | 245 | 240 |
| March 2020 dash for cash | 7 | 5 | 4 | 2 |
| September 2022 gilt disruption | 6 | 1 | 0 | 0 |
| March 2023 banking stress | 5 | 0 | 0 | 0 |
| July and August 2023 | 43 | 12 | 31 | 28 |
| January 2025 to October 2026 | 458 | 31 | 44 | 38 |

The forest's first March 2020 flag was on the trading date 18 March. Both matching checks first flagged on 19 March. The one-spread benchmark first flagged on 17 March and flagged six of seven sessions in that episode. In the gilt window, the forest flagged 23 September. Both matching comparisons recorded zero flags. The full daily model flagged 30 September. The source publication lag applies to all trading dates in this table.

The original daily model scored 1,822 dates and flagged 217. Its one-spread rule flagged 474 on those same dates. On 464 daily dates in the later comparison it flagged 215, while the full daily model flagged 30. The dates without independent event labels show alert frequency. Across the five reviewed windows, the identical-period comparison and first-flag dates for all five rules are available in the hosted evidence file. [Methods and counts](https://github.com/bnelabs/beacon-rust/actions/runs/46567988063)

Stopping the input at December 2022 and then adding later observations left all 854 earlier daily scores and 840 earlier three-session and forest scores identical. Every comparison placed the end of alert-setting before the first session being checked. The explanatory view for 28 September 2022 returned five measured inputs and the eight closest earlier trading sessions.

**Decision.** Ship the UK checks as historical research. The detector covers unsecured sterling overnight funding. An operational warning claim requires the separate test on independently dated events and quiet periods. [Forecast criteria](forecast-evidence.md)

## Release verification

The fresh Apple Silicon bundle collected the UK history and fit all three detectors on the M1 Air. The result matched the hosted numerical evidence. The desktop map showed the UK marker, current score, earlier stress windows and all five signal explanations. The native CLI replayed its own result and the browser export with networking denied. The local assistant advertised the UK market and matched the score and input checksum when it replayed a selected report offline. [Apple Silicon build and suite](https://github.com/bnelabs/beacon-rust/actions/runs/46567992265) · [Mac release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.17.0)

The live WebAssembly engine matched the M1 market scores and episode counts and reproduced its report. The hosted phone test opened UK funding from Data sources, built the map, reopened it after going offline, and fit an earlier range with the saved source copy. Browser receipts show both when GitHub collected the original Bank of England response and when the browser received it. The browser assistant test computed a UK score using the official copy. The separate SEC import check passed after preserving a company ID typed during the workspace load. [Browser suite and deployment](https://github.com/bnelabs/beacon-rust/actions/runs/46569069166) · [UK funding entry point](https://bnelabs.github.io/beacon-rust/#sources)

The Mac effect table uses signed numbers and can display an exactly zero change as `-0.0000`. The reported value remains zero.

An independent Apple Silicon runner downloaded the public zip, checked its SHA-256 and launched the app in a fresh account. [Public download verification](https://github.com/bnelabs/beacon-rust/actions/runs/46570371537)
