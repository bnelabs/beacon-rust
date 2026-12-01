# Finding unusual funding patterns with an isolation forest

Can a model that learns combinations of funding signals catch useful cases that the matching model misses? The map describes wholesale funding conditions after the signals for a trading session have been published. It covers the US and euro-area markets represented by the selected sources.

## Comparison set before fitting

- Use the certified market inputs and date range from the [three-session study](funding-patterns.md). Build one market model from the last three complete, consecutive sessions. Include all six US signals or all five euro-area signals. Use the same fits, data gaps, training endpoints and signal scales as the three-session matching model. Each calibration pattern must finish before the first session of the pattern it helps score.
- Fit 128 trees per monthly window. Each tree uses 128 distinct earlier patterns sampled without replacement. At each split, choose a varying coordinate at random, then choose a cut uniformly within its observed range. Stop at a single example, an identical group, or seven cuts. A pattern gets a higher score when it takes fewer cuts to separate it. Use the standard isolation score with the exact expected path-length correction. The forest uses a fixed seed and a documented recipe so saved runs can be repeated. [Isolation forest paper](https://doi.org/10.1145/2133360.2133363)
- Set each method's alert level at the 97.5th percentile of its separate calibration scores using nearest rank. Flag scores strictly above it. Compare the forest with three-session and single-session matching on the dates all three can score. Report how many dates from the daily workbench were lost.
- Reuse the historical episode and comparison dates from the earlier study. Report sessions covered, dates flagged, and first flag by method for September 2019, March 2020, March 2023, April 2025 and late 2025. Report counts separately for January 2025 through October 2026. Those later dates include periods without event labels. Count flags there without treating every unlabelled day as a known false alert.
- To help explain any selected date, replace one funding signal across all three days with its earlier fitting median and score that pattern again. Show the change from the original score for every signal. The replacement describes how the fitted model responds to that change. Other signals can be related, and the changes need not add up to the original score.

The earlier workbench is the default while this comparison is under review. The cases here have already been used to review the matching methods. An operational change needs a separate later assessment with independently recorded events and quiet periods. The [forecast review](forecast-evidence.md) governs claims about advance warning.

## Results on official funding history

The hosted WebAssembly run collected 30,330 source fields from 43 New York Fed and ECB batches. All three models scored the same 3,249 market sessions. The daily workbench could score 3,289 sessions, including 40 that the three-session comparison lacked enough complete data to score. Collection took 53.9 seconds. Fitting the models, scoring the dates and returning the report took 576 ms on the hosted runner. Exact replay took 607 ms. [Source receipts and replay checks](https://github.com/bnelabs/beacon-rust/actions/runs/46553072213)

| Window | Market | Matched sessions | Isolation forest flags | Three-session matching flags | Single-session matching flags |
| --- | --- | ---: | ---: | ---: | ---: |
| Full review | United States | 1,787 of 1,809 | 229 | 217 | 204 |
| Full review | Euro area | 1,462 of 1,480 | 176 | 146 | 141 |
| January 2025 to October 2026 | United States | 451 of 457 | 34 | 15 | 18 |
| January 2025 to October 2026 | Euro area | 462 of 468 | 73 | 58 | 52 |
| September 2019 repo squeeze | United States | 3 of 3 | 2 | 3 | 3 |
| March 2020 dash for cash | United States | 5 of 5 | 5 | 5 | 5 |
| March 2020 dash for cash | Euro area | 0 of 0 | — | — | — |
| March 2023 banking stress | United States | 5 of 5 | 2 | 0 | 0 |
| March 2023 banking stress | Euro area | 5 of 5 | 0 | 0 | 0 |
| April 2025 comparison | United States | 11 of 11 | 3 | 3 | 1 |
| Late-2025 repo pressure | United States | 67 of 67 | 17 | 6 | 8 |

The forest flagged 13 March 2023. That trading date followed the first bank failures. Both matching methods missed the five-session US window. In September 2019 the forest first flagged on the 17th, one trading session after the matching methods. All three first flagged the March 2020 US window on the 16th. In the late-2025 US pressure window, single-session matching first flagged on 25 September, the forest on 1 October, and three-session matching on 30 October. [Episode dates and sources](funding-patterns.md#dates-and-evidence)

On 17 September 2019 the forest scored 0.7079 against a level of 0.6538 set on earlier dates. Holding the trade-rate spread at its usual value for all three sessions lowered the score by 0.0806. Holding trading volume at its usual value lowered it by 0.0137. In a separate input check, doubling only the observed trading volume for the 17th raised the score to 0.7220. The fitted alert level stayed at 0.6538. The effect table tests the model's response to individual changes in its inputs. [Score and sensitivity evidence](https://github.com/bnelabs/beacon-rust/actions/runs/46553072213)

**Decision.** Keep the forest available as a research comparison. It found some US banking stress missed by the matching methods, flagged later in the September 2019 episode, and flagged more often in the largely unlabelled 2025–2026 period. Those counts measure how often it flagged. More independently labelled episodes and quiet dates are needed to measure accuracy or advance warning.

## App verification

In the public browser app, open **Liquidity stress**, build the map, then select **Isolation forest**. The hosted browser checks covered a full fit, selecting the model, opening its signal effects, export and offline restart. Chromium desktop, iPhone-profile WebKit and Pixel-profile Chromium ran the shared Rust model in WebAssembly. The earlier workbook research benchmark still passed its hosted replay check. [Open the map](https://bnelabs.github.io/beacon-rust/#liquidity) · [Hosted browser checks](https://github.com/bnelabs/beacon-rust/actions/runs/46553072213)

On the M1 Air, the fresh arm64 bundle collected the original US market data through 20 September 2019 and scored 36 sessions. With networking denied, the CLI, the local assistant and the published WebAssembly engine reproduced the saved result. The public browser reloaded the export and displayed the score of 0.7079 and alert level of 0.6538 for 17 September. The native startup check reached the first usable frame in about 386 ms and settled at 168 MiB of resident memory. It then closed the app. [Apple Silicon build and tests](https://github.com/bnelabs/beacon-rust/actions/runs/46552587952) · [Apple Silicon release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.14.0)

An independent runner verified the public zip against its checksum, launched it through macOS Launch Services in a fresh account, and replayed the offline clearing check. [Public download verification](https://github.com/bnelabs/beacon-rust/actions/runs/46554214453)

The final browser layout keeps each score change beside its signal as labels wrap. Both hosted phone profiles checked that all six US values fit in the result card. The README screenshot uses the original September 2019 report from the Mac. [Published layout checks](https://github.com/bnelabs/beacon-rust/actions/runs/46554343527)
