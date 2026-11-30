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

The retrospective review and comparison rules are recorded. A new dated vintage dataset, a sealed later evaluation period, and Rust results on that period remain necessary for forecast release.
