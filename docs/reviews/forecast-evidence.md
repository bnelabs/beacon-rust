# Forecast evidence review

The five frozen BEACON 6.2.4 runs are evidence about their specific inputs and periods. The newest report passed two of eleven indicators, short of its family rule. A broad early-warning claim remains unapproved. Exact replay of those experiments is a compatibility check. Approval for a new forecast requires a separately frozen check on later data.

| Original run | Indicators tested | Indicators that passed its criteria |
| --- | ---: | ---: |
| [Version 1](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/docs/prereg/runs/early_warning_v1/report.md) | 1 | 0 |
| [Version 2](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/docs/prereg/runs/early_warning_v2/report.md) | 3 | 0 |
| [Version 3](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/docs/prereg/runs/early_warning_v3/report.md) | 3 | 0 |
| [Version 4](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/docs/prereg/runs/early_warning_v4/report.md) | 5 | 1 |
| [Version 5](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/docs/prereg/runs/early_warning_v5/report.md) | 11 | 2 |

Version 5 used a chronological split. Training ended in 2006 and evaluation covered 2007 through 2024. The two passes were the US crude oil price series (DCOILWTICO) and St. Louis Financial Stress Index (STLFSI4). Short-history and restricted series kept their exclusions. The BIS experiment declared a specific gap series key in its manifest. Import checks should preserve that identifier and its terms. [Version 5 checks and exclusions](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/docs/prereg/runs/early_warning_v5/report.md#L72-L114) · [Version 5 input manifest](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/data/prereg/v5/manifest.json)

Each archived CSV records observation dates and values. The fetch date and hash document the frozen file. Reproducing what operators could have known on earlier dates also needs timestamped historical releases. Keep the original files and cutoff logic for exact reference comparisons, then grade a new experiment with publication and receipt times. [Example frozen data file](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/data/prereg/v5/FRED_STLFSI4.csv)

## Before fitting a new model

Freeze the target series and units, forecast dates and horizon, calendar, training and tuning dates, evaluation dates, thresholds, and earliest permitted dataset receipt. Record the full identifier and digest of each input. Preserve the historical values available on each forecast date. Exclude records whose values or labels were still unavailable and report excluded dates and series. Select parameters within the training period. Use the same dates and records for every model and comparison.

| Workflow | Simple comparisons | Checks to publish |
| --- | --- | --- |
| Forecast an indicator level | Last available value, seasonal repeat where the series has a declared season, and a model using the previous value (AR(1)) | Error in the indicator's units by series and horizon, along with paired uncertainty and coverage |
| Estimate a range | Historical forecast-error range and a fixed interval calibrated on earlier data | Target and observed coverage, mean width, sample counts, and coverage during stress |
| Warn of a stress event | Last available level, AR(1), and the historical event rate | Average precision, event coverage, typical warning lead, false alerts per quiet year, and error of the probabilities where the model reports probabilities |

For a stress-warning comparison, preserve the archived track-specific lead requirements and limit false alerts to four per quiet year. Require improvement over both last-value and AR(1) comparisons in ranking and average precision on identical dates. Report uncertainty using whole time blocks where forecast windows overlap. Apply the declared multiple-comparison rule across candidate targets. For a family-wide claim, retain the original rule of at least three evaluated indicators and passes on at least half of them. [Frozen legacy criteria](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/docs/prereg/runs/early_warning_v5/report.md#L72-L84)

A candidate for ranges under changing conditions is adaptive conformal prediction. Compare it with the fixed historical-error interval inside the same study. Check coverage and width during calm and stress periods. Keep its choice of update speed inside the training period. [Adaptive conformal inference study](https://arxiv.org/abs/2106.00170)

The retrospective review and comparison rules are recorded. An operational forecast release still requires a separately sealed later evaluation period and the relevant forecasting or warning checks.

The weekly US funding study compares two models and two benchmark rules across 363 matched weekly checks. It uses dated Fed primary credit and six market signals. The later evaluation covers January 2025 to October 2026. The comparison evaluates recognition of funding pressure already present at each check. Advancing it to a warning model requires additional independently labelled events and prospective evidence. [Weekly protocol and results](weekly-funding-protocol.md)

The three-session study scored 3,249 matched market dates with a second nonlinear detector. It used the same fitting endpoints and evaluated the same later dates as its single-session comparison. The case checks support keeping the three-session result available for research alongside the daily default. [Three-session results](funding-patterns.md#results-on-official-history)

The isolation forest repeated the comparison on those same 3,249 sessions. It flagged two of five US sessions during the March 2023 banking episode. Both matching models flagged zero. The forest flagged later in the September 2019 episode and more often overall during January 2025 to October 2026. It remains a historical research model. [Isolation forest backtest](funding-isolation-forest.md#results-on-official-funding-history)

The United Kingdom extension compares the same three methods on 1,794 matched dates. It checks the March 2020 dash for cash and September 2022 gilt disruption against the daily and one-spread rules. The Bank of England dataset covers unsecured overnight funding. The results remain historical research. [Sterling review](sterling-funding.md)

The three-indicator study fitted one- and three-month growth forecasts using monthly archives for production, housing and payrolls. Its matching method reduced payroll point errors against the required comparisons at both horizons. Its ranges missed the preset coverage requirement. The published result remains a research comparison. [Three-indicator study and release decision](multisource-forecast.md)

The monthly workbench used boosted trees on the same three archives for one-month payroll changes. It averaged 0.355 log percent error on 82 later dates. Its ranges covered 57 of those dates and its April 2020 forecast missed the collapse. The workbench also tests user-selected feeds with enough dated local receipts. [Monthly method and decision](monthly-workbench.md)

The weekly Fed borrowing study tested boosted trees on 148 later weeks with four separate surges. The trees using dated bank balance sheets flagged none at the preset threshold and averaged more error than the previous balance. They remain a research model. The first forward forecast was recorded before its target Wednesday. [Weekly borrowing review and forward receipt](discount-window-outlook.md)

The forward grader verified the saved 2 December 2026 forecast against its original archives. The first outcome is pending. Separately, the historical US funding comparison checked the effect of adding two repo balance signals on 1,222 matched sessions. The forest with balances missed the March 2023 window. It remains available for research. [Forward grading evidence](discount-window-outlook.md) · [Historical funding comparison](repo-funding-model.md)

## First real-data benchmark

The first Rust forecast review uses the Philadelphia Fed's monthly vintage of the seasonally adjusted US Consumer Price Index (PCPI). Each column records the price history available just after that month's release. The end of that month is the cutoff. The next observation is scored against its value in the following month's archive. Missing releases stay visible and every method uses the same months. The review uses the source's historical availability and records when BEACON acquired the workbook separately. [PCPI data and documentation](https://www.philadelphiafed.org/surveys-and-data/real-time-data-research/pcpi)

Reserve January 2012 through December 2018 for choosing future settings. For this comparison, use January 2019 through December 2021 to set the forecast range, and January 2022 through December 2024 as the held-out period. Compare carrying the last value forward, repeating the value from a year earlier, using a model fitted to the previous value (AR(1)), and using a recent median change in prices. Train each fitted method on the 60 most recent consecutive months visible at the cutoff. Report matched counts, average absolute error in index points, paired uncertainty across quarter-length time blocks, and which dates were excluded. For ranges, report how often the observed value falls inside the range and how wide it is.

The published November 2026 workbook was downloaded on 30 November 2026. It contained 337 dated columns. Its SHA-256 was `fb53489950fd362a4f23174d3ccd338c29552cf31f978608ed81997656032f79`.

These fixed rules establish a starting comparison for one indicator. A model can advance only if it improves on both the last-value and AR(1) comparisons on the matched holdout, and its uncertainty and runtime are reported. Broader claims need a separate family of indicators and the stress-warning checks above.

The hosted WebAssembly run used all 36 months in each window and reproduced the exported report on replay. The workbook read and comparison took 249 milliseconds on that GitHub runner. The comparison digest is `47bf7cd2709cb80ffadefb729ad6ece404db188c3fc9d55ffc436a6b85c0e917`. The public app also opened the original workbook and replayed the exported comparison in Chrome on an M1 Air. Use **Workspaces → Verify a saved result** to open saved reports from this version of the study. [Hosted forecast check](https://github.com/bnelabs/beacon-rust/actions/runs/46478029805) · [Browser workspaces](https://bnelabs.github.io/beacon-rust/#workspace)

| Method | Average absolute error (index points) | Months inside the forecast range | Average range width (index points) |
| --- | ---: | ---: | ---: |
| Last available value | 1.068 | 31 of 36 | 4.312 |
| Value from a year earlier | 14.263 | 22 of 36 | 32.524 |
| Model fitted to the previous value (AR(1)) | 0.908 | 30 of 36 | 3.170 |
| Median recent change | 0.736 | 33 of 36 | 3.892 |

Median recent change reduced average error by 0.332 index points versus the last available value. The paired 95% interval for the error difference was −0.535 to −0.132. The difference against the fitted previous-value method was −0.172, with an interval of −0.553 to 0.230. The second comparison remains inconclusive. Keep this method in the research inventory pending a separate evaluation.

## Historical monthly fitting check

On 30 November 2026, the public browser version at `f2a045f` collected the official BLS consumer price series `CUUR0000SA0` and unemployment series `LNS14000000` from their public API on an M1 Air. Each response contained 118 months from January 2017 through October 2026. The published October 2025 observation was unavailable in both series. The fit used 59 consecutive-month pairs ending in October 2024. The comparison used 21 of 24 later months. October 2025, November 2025, and October 2026 lacked an observed value, a prior-month value, or a year-earlier value. Every method used the same 21 months. [BLS API](https://www.bls.gov/developers/api_signature_v2.htm) · [Hosted workflow checks](https://github.com/bnelabs/beacon-rust/actions/runs/46488199963)

| Series and error unit | Fitted previous-value model | Last month | Same month last year |
| --- | ---: | ---: | ---: |
| US consumer prices, index points | 0.7825 | 1.1830 | 9.4490 |
| US unemployment, percentage points | 0.1475 | 0.0857 | 0.2190 |

The CPI fit led this comparison. Carrying forward the last value led for unemployment. The old reports retain their fitted parameters and normalized source data. BEACON checked export and offline replay in hosted Chromium and tested fitting a user CSV in an iPhone WebKit profile. The experiment used the data published at collection time. Version 0.7.0 replaced this training screen with **Liquidity stress**. Use **Open a saved funding report** there to replay a saved monthly report. [Historical method](https://github.com/bnelabs/beacon-rust/blob/f2a045fb9db91caa964b2b31ade8c3665dfbc84b/web/README.md#collect-data-and-train) · [Liquidity stress review](liquidity-stress.md)
