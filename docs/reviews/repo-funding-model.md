# Does repo outstanding help identify unusual US funding?

## Protocol recorded before scoring

Fit two versions of the existing three-session isolation forest. One learns US overnight borrowing rates and trading volumes from the New York Fed. The other also learns changes in two preliminary balances outstanding published by the Office of Financial Research (OFR). Both OFR series cover centrally cleared delivery-versus-payment repos. One covers overnight and open contracts. The other covers contracts longer than 30 days. The model sees those two maturity groups. [New York Fed definitions](https://www.newyorkfed.org/markets/reference-rates/sofr) · [OFR methodology and release schedule](https://www.financialresearch.gov/short-term-funding-monitor/documentation/)

- Evaluate the official histories through 31 October 2026. Form each change from strictly positive balances on consecutive complete US funding sessions, starting on or after 9 September 2020, when the preliminary series began publication. Express the two changes separately as 100 times the change in the natural log of each balance. Missing and withheld values leave a gap. Preserve the two raw response checksums, dates and receipt times in the replayable result.
- Match the two forests on every training, alert-setting and later three-session window. Drop a window if either balance change is unavailable on any of its three sessions. Train within the same rolling calendar blocks as the existing US workbench. Require at least 200 training windows and 45 alert-setting windows. Leave one extra session at the end of each earlier block so that the prior balance used to calculate each change is outside that block. Use 128 trees, 128 cases per tree, the existing deterministic seed and the 97.5th percentile rule. Scale the signals using each matched training period only. [Existing model settings](funding-isolation-forest.md)
- Report input coverage, later sessions that could be compared, fits, dates flagged by each forest and dates flagged only by each model. Reuse the documented March 2023 US banking stress, April 2025 comparison, late-2025 US repo pressure and January 2025 through October 2026 frequency windows. Report first flagged date and scores where the models disagree. Treat days without an independent label as unclassified. [Episode dates and source evidence](funding-patterns.md#dates-and-evidence)
- Keep the comparison a research option. Consider a later sealed validation only if the additional balances find more cases in the March 2023 window with at most as many flags in the January 2025 through October 2026 window. Point-in-time validation would require the preliminary readings as originally published and separate, independently assigned test outcomes.

The report describes dates after the readings have been released. The preliminary OFR figures usually follow one trading day later. Today’s source response can reconstruct earlier dates, with any corrections it contains. The receipt records when BEACON obtained this copy. [OFR publication and revision information](https://www.financialresearch.gov/short-term-funding-monitor/documentation/)

## Run the comparison

Open **Train liquidity models**, select **United States**, and turn on **Compare with US repo balances**. Keep the full date range to check the March 2023 episode. The map shows the forest with balances. Choose a date to see both forests' scores and the signals that changed the result. Open **Data coverage, fitting dates and checksums** for the two source receipts. Export the result to replay the fitted windows and scores offline on another device. [Open the workbench](https://bnelabs.github.io/beacon-rust/#training)

The Mac command-line tool can write and replay the same report.

```sh
beacon liquidity fit --market us --from 2018-04-03 --through 2026-10-31 \
  --include-us-repo-balances --output us-funding.json
beacon liquidity replay us-funding.json
```

The local assistant can request the comparison by setting `include_us_repo_balances` to `true` in `fit_liquidity`. For an offline check, provide the saved report when starting the connection and use `replay_liquidity`. [Assistant setup](../model-tools.md#inspect-liquidity-with-a-local-assistant)

## Results from official history

The hosted check read 15,037 New York Fed fields and 3,066 OFR positions. Each OFR series contained one unavailable date and covered 9 September 2020 through 30 October 2026. Of 1,532 eligible US sessions, 1,520 had both balances for the current and previous sessions. The remaining 12 left a gap in the inputs. Both forests trained across 60 monthly fits and scored the same 1,222 later sessions. Collection and fitting took 8.120 seconds combined. Offline recalculation took 0.683 seconds and reproduced the report byte for byte. These are hosted CPU timings. [Source receipts, tests and scores](https://github.com/bnelabs/beacon-rust/actions/runs/46623363457)

| Dates | Sessions compared | Rates and trading only | With repo balances |
| --- | ---: | ---: | ---: |
| Full history | 1,222 | 138 flags | 109 flags |
| 13–17 March 2023 banking stress | 5 | 1 flag | 0 flags |
| 2–16 April 2025 | 11 | 2 flags | 1 flag |
| 24 September–31 December 2025 repo pressure | 67 | 16 flags | 12 flags |
| January 2025 through October 2026 | 448 | 30 flags | 28 flags |

The rates-and-trades forest flagged 13 March 2023 after the first bank closures. It scored 0.6227 on that date. The forest with balances scored 0.5534 and stayed within its own alert level. Over the full history, 48 dates were flagged by the rates-and-trades forest alone and 19 by the forest with balances alone. The later frequency comparison includes dates without independent labels.

**Decision.** Keep the balance comparison available for research. It missed the March episode test recorded before scoring. The results support inspecting how the extra signals affect specific dates. The broader claim that they improve detection would require separate evidence. [Review protocol at the recorded revision](https://github.com/bnelabs/beacon-rust/blob/616c7cb/docs/reviews/repo-funding-model.md)

## Browser verification

The browser collected and checked the same official source values, trained both forests in WebAssembly, and reproduced all 1,222 matched scores from the Linux CLI run. Each collector retained its own receipt times. Hosted Chromium verified a live collection, and iPhone WebKit and Android Chromium profiles reopened the same report offline. The phone checks opened all eight signal effects and confirmed that their values fitted within the card. The deployed WebAssembly module replayed both saved reports exactly with networking denied on an M1 Air. [Public workbench](https://bnelabs.github.io/beacon-rust/#training) · [Hosted checks and screenshots](https://github.com/bnelabs/beacon-rust/actions/runs/46623613525)

## Apple Silicon verification

The fresh 0.25.0 bundle reproduced the original Linux report byte for byte on the M1 Air and also replayed the report exported by the browser. The M1 Air replay of the Linux report took 0.78 seconds with networking denied. Its local assistant returned the same observed scores and input checksum for 13 March 2023. The public archive passed a separate fresh-account launch. [Apple Silicon build](https://github.com/bnelabs/beacon-rust/actions/runs/46623363425) · [Public download and launch](https://github.com/bnelabs/beacon-rust/actions/runs/46625522398)
