# Forecast next Wednesday’s Fed borrowing

This study asks whether dated bank balance sheets improve an estimate of next Wednesday’s aggregate Fed primary credit balance. Primary credit is a specific discount-window program. A rise can reflect borrowing decisions and program use. It cannot establish which institutions are under stress. [Fed discount window](https://www.federalreserve.gov/regreform/discount-window.htm) · [H.4.1 releases](https://www.federalreserve.gov/releases/h41/) · [H.8 releases and timing](https://www.federalreserve.gov/releases/h8/)

## Rules set before fitting

- Use Wednesday balances from the Board’s dated H.4.1 releases beginning 4 April 2018. The outcome is the level in the first archived release for the target Wednesday. A rise of at least USD 2 billion and at least 25% over the preceding Wednesday is a surge. Use March 2020 and March 2023 as named diagnostic windows. Leave dates without the necessary releases unscored.
- Each weekly cutoff is Tuesday at 00:00 in New York. The two preceding Wednesday primary credit levels must both be public by then. Use the newest eligible H.8 release. Take its latest two consecutive weekly readings in Table 2, the seasonally adjusted balance sheet for all commercial banks. Require the latest represented Wednesday to precede the cutoff and be within 21 days of the target Wednesday. Keep the original release date, the raw page checksum and the archive receipt. Use an exact H.4.1 release time where verified. A release with only a printed date enters after that date ends in New York. For a prospective receipt, all inputs must also have been obtained by issuance. [H.8 population and units](https://www.federalreserve.gov/releases/h8/about.htm)
- Before each cutoff, train from the preceding 156 target weeks. Use only rows whose own inputs were public by their own cutoffs and whose outcome was public by the current cutoff. Require at least 78 complete training rows. For a historical check use the preserved archive pages as available publication evidence. A printed date limits earliest use of the copy. Later changes to an archive page may be impossible to date. The analysis keeps revised cover dates and never backdates the time BEACON acquired a page.
- Use the same dates for every method. Fit changes in `ln(1 + primary credit in billions of dollars)` and convert estimates back to nonnegative dollar balances. Compare carrying the prior balance forward, continuing its previous log change, fitting the next log balance from the previous log balance (AR(1), slope bounded from 0 to 0.98), boosted trees using only the two primary credit signals, and boosted trees also using the H.8 signals. The two credit inputs are the previous log level and previous log change. The additional inputs are percentage log changes in cash assets, deposits and borrowings, plus cash assets as a percentage of deposits. Both tree models use 24 depth-two trees, step size 0.12 and at least eight cases per leaf. Each round fits the median of remaining errors in each leaf. [Boosting method](https://doi.org/10.1214/aos/1013203451)
- Save rolling checks from before 2022 for diagnostics. Set 90% ranges from absolute log errors on target dates in 2022 and 2023 using the finite-sample upper order statistic. Require 78 range-setting weeks. Keep those ranges fixed in log units for the later review from 3 January 2024 through 28 October 2026. The models continue to learn from earlier outcomes after their release. The feature list, settings, event definition and scoring rules stay fixed.

## Evidence required to advance

Report matched weeks, observed surges and separate episodes of consecutive surge weeks. Measure average absolute error in billions of dollars, range coverage and width, average precision for ranking surges by the predicted dollar rise, and counts of correctly flagged surges and false alerts. A method issues an experimental flag when its predicted balance meets the same surge rule. Compare each method on the same weeks. Report an uncertainty range for paired errors by resampling blocks of six adjacent scored weeks. An advance needs at least eight distinct surge episodes, 85% observed range coverage, lower average error with the upper paired 95% bound below zero versus carry-forward, AR(1) and the credit-only trees, better average precision than all four comparisons, and at most four false alerts per 52 evaluated non-surge weeks.

Accept later prospective evidence separately. Record the target and prediction before its Wednesday begins in New York, along with the issuance time, input-source digests and competing predictions. Do not replace that record after the outcome. The first eligible prospective target is 2 December 2026. The prospective review needs at least 26 scored weeks and eight separate surge episodes, with the same comparison criteria. A Fed borrowing forecast stays separate from a general claim about early warning of banking or market crises.

## Archive checks before scoring

The Fed’s 21 December 2020 archive entry has a cover dated 18 December. Keep both dates and wait until the later one ends in New York. The calendar’s 11 November 2022 link returns HTTP 403. The Fed also has a dated release for 10 November, which the collector checks separately and records as an explicit addition. The failed link stays in the collection report. These source corrections were made before examining any model scores. [December 2020 archive](https://www.federalreserve.gov/releases/h8/20201221/) · [November 2022 release](https://www.federalreserve.gov/releases/h8/20221110/)

## Historical results and release decision

**Keep this model in research.** The bank-balance trees ranked surges higher than the other methods. At the fixed alert threshold they flagged zero of four surges. Their average error was USD 620 million, compared with USD 593 million from carrying last week’s balance forward. The four surges were separate episodes, below the eight required. The model passed the range coverage and quiet-week alert limits. It fell short on the paired error tests. [Hosted backtest and evidence files](https://github.com/bnelabs/beacon-rust/actions/runs/46596670150)

The archive has 452 dated releases from each Fed source. The model set its ranges from 104 weeks in 2022 and 2023. It scored all 148 Wednesdays from 3 January 2024 through 28 October 2026. Each of those forecasts used 156 earlier weeks. Two early dates lacked prior borrowing releases and 78 lacked enough training history. The Rust command fitted, scored and exported the study in 1.123 seconds on the hosted Linux runner. That measurement starts with the two prepared archives. The same command reproduced the report byte for byte, and a separate verifier checked source dates, training counts, range calibration and scores. [Hosted source collection and replay](https://github.com/bnelabs/beacon-rust/actions/runs/46596670150)

| Method | Average error (USD billion) | Weeks inside range | Mean width (USD billion) | Average precision | Surges flagged | False alerts |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Last balance | 0.593 | 146 of 148 | 5.831 | 0.027 | 0 | 0 |
| Continue the previous change | 0.878 | 145 of 148 | 8.584 | 0.035 | 0 | 6 |
| Reference fitted on the prior balance (AR(1)) | 0.624 | 145 of 148 | 5.588 | 0.029 | 0 | 0 |
| Trees using Fed borrowing only | 0.612 | 146 of 148 | 6.006 | 0.026 | 0 | 0 |
| Trees with bank balance sheets and Fed borrowing | **0.620** | **146 of 148** | **5.801** | **0.200** | **0** | **0** |

Average precision measures how often observed surges rise to the top of the ranking. The fixed surge threshold governs the actual alert count. The bank-balance model’s paired average error difference versus the last balance was +USD 27.3 million. The 95% range was −USD 4.8 million to +USD 60.0 million. The ranges versus the prior-balance reference and the credit-only trees also included zero. The check sampled non-overlapping blocks of six consecutive scored dates, including the last short block.

The model also missed the increases to USD 28.224 billion on 18 March 2020 and USD 152.853 billion on 15 March 2023. Before those Wednesdays it estimated USD 0.003 billion and USD 4.422 billion, respectively. These two dates are diagnostics outside the scored period. Since April 2025 the Fed can estimate some smaller banks’ intervening weeks from monthly reports. Together with the aggregate coverage and the release lag, that limits how much this source can say about sudden changes at individual banks. [Fed primary credit release, March 2020](https://www.federalreserve.gov/releases/h41/20200319/) · [Fed primary credit release, March 2023](https://www.federalreserve.gov/releases/h41/20230316/) · [Fed H.8 methodology](https://www.federalreserve.gov/releases/h8/about.htm)

## First forward record and replay

The hosted workflow issued the 2 December 2026 research forecast on 1 December at 07:19 UTC. The last borrowing balance was USD 8.886 billion. The bank-balance trees estimated USD 8.397 billion with a range from USD 4.769 billion to USD 14.306 billion. The receipt freezes all five estimates and their cutoff. Its fingerprints tie it to the archives, which carry the receipt times. The outcome is pending. The forecast stays off the alert map. [Dated forecast receipt](../../fixtures/discount-window/forecast-2026-12-02.json) · [Timestamped hosted run](https://github.com/bnelabs/beacon-rust/actions/runs/46596670150)

The full Apple Silicon suite passed. The verified arm64 bundle replayed the study twice offline on an M1 Air and produced the same file each time. It matched the Linux run’s inputs, dates, alerts and release decision. Over 5,928 floating-point values, the largest absolute difference between the two platforms was `1.42e-13`. [Hosted Apple Silicon checks](https://github.com/bnelabs/beacon-rust/actions/runs/46597077454)

### Grade a recorded forecast

Put the issued JSON file and the two original source archives in one folder, named `forecast-receipt.json`, `banks.json` and `primary-credit.json`. Pass that folder with `--issued`. Repeat the flag for additional target weeks. Give the grader a separate archive of H.4.1 outcomes. Save each receipt and its input archives before the target begins so the record can be checked later. [Frozen first forecast and inputs](../../fixtures/discount-window/README.md)

```sh
beacon borrowing-outlook score --issued issued-2026-12-02 \
  --outcomes later-h41-releases.json --output forward-review.json
```

The grader refits the recipe using the original archives and checks the saved forecast. It uses the saved numbers for grading. Its check allows an absolute difference of `1e-10` for floating-point estimates replayed on another platform. Dates, methods, decisions and fingerprints must match exactly. A successful replay checks consistency with the original archives. The original hosted receipt or another independent publication record establishes when those bytes were registered.

For each target, the report waits until the outcome was both released and received by the chosen cutoff. Use `--cutoff` to replay an earlier review. A pending week contributes no errors or alerts. The report counts Wednesdays without a saved forecast from the first planned target through the latest recorded target. Compare forecast errors and alert counts on the same weeks. The forward comparison reports paired uncertainty after 26 scored weeks and applies the original tests, including the eight distinct surge episodes. [Fed release schedule](https://www.federalreserve.gov/releases/h41/)

The hosted grading workflow reads the first receipt from the published issuance commit, checks its checksum against the original hosted receipt, and checks the Fed calendar around that target. Its evidence retains the normalized outcome archive, the receipt and the grading cutoff.

On 1 December 2026 the hosted check verified the 2 December receipt and reported one pending target and zero scored weeks. The most recent release in the collection was 27 November. The M1 Air replayed the same saved receipt twice with networking denied and produced identical grading reports. The historical study matched the Linux reference across 8,523 numerical fields, with a maximum absolute difference of `1.42e-13`. [Hosted grader and official calendar check](https://github.com/bnelabs/beacon-rust/actions/runs/46621317009) · [Apple Silicon build used for offline checks](https://github.com/bnelabs/beacon-rust/actions/runs/46619675237)

With a `beacon` executable built from the current source, run this at the repository root to reproduce the historical report offline. Use a new output filename.

```sh
beacon borrowing-outlook study \
  --banks fixtures/discount-window/h8-through-2026-11-27.json \
  --credit fixtures/discount-window/h41-through-2026-11-25.json \
  --output borrowing-study.json
```
