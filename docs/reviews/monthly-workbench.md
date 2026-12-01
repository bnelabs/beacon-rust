# Monthly forecast workbench

## Rules set before fitting

The workbench predicts one month's change in a chosen target. Its first research comparison uses US payroll employment as the target and combines payrolls, industrial production and housing starts. Use the original Philadelphia Fed monthly workbooks with historical releases. Begin with January 2004 forecast origins. Set forecast ranges on origins from January 2014 through September 2018. Evaluate origins from January 2019 through July 2026. Print the original workbook hashes and any missing forecast months. [Philadelphia Fed archive](https://www.philadelphiafed.org/surveys-and-data/real-time-data-research/real-time-data-set-full-time-series-history)

The checks run at the end of each month in UTC. For a June check, use the May level and its changes from April and February. Estimate the change from May to June. Score it from the July release, using both levels from that release. Revisions issued after the relevant cutoff stay out of both the inputs and the scored outcome. Use 100 times the natural log of the ratio for the official comparison. With user data, use level differences in the original units. For a series with multiple observations in a month, use its latest eligible observation in that month. A blank on that date stays blank. Never carry a value into another month. For local data, certification, first receipt and any declared publication time must all precede or equal the cutoff. Historical archive columns use the publisher's month. Keep the later workbook receipt separately.

Train on complete cases from the earlier 120 calendar months. Include a case once its scheduled outcome release is available. Require at least 60 cases, 24 valid calibration dates and 48 valid evaluation dates. Use the same scored dates for every method and record the dates excluded for a missing input, outcome, seasonal comparison or fitting history.

| Method | Rule |
| --- | --- |
| No change | Carry the last available target level forward. The forecast change is zero. |
| Same month last year | Use the year-earlier change observed in the current release. |
| Previous change | Fit a first-order autoregression on consecutive target changes available in the same 120-month window. Require 60 consecutive pairs in total. Limit its slope to between −0.98 and 0.98. |
| Typical recent change | Use the median of the known one-month outcomes in the training cases. |
| Boosted trees | Start at the median known outcome. Add 24 depth-two trees with a step size of 0.12 and at least eight training cases per leaf. Choose splits using the signs of the preceding errors and fit the median error in each leaf. Order signals by source ID and lag. Break ties by feature order, then the lower threshold. [Friedman's method](https://doi.org/10.1214/aos/1013203451) |

Calculate errors in the forecast units. Use the same fixed 90% range rule and paired six-month block comparison as the archived three-indicator study. Require the upper bound of the 95% interval for the difference in mean absolute error to be below zero for no change, previous change and whichever simple rule was strongest in calibration. Require at least 85% range coverage in the evaluation. Record the March through June 2020 observations and errors individually. A passing historical result would still need a sealed prospective test. A claim about liquidity-shock lead time requires a separate event study. [Archived comparison rules](multisource-forecast.md) · [Forecast release criteria](forecast-evidence.md)

## Public payroll results

The independent test read all three original workbooks, reconciled every extracted level, checked the history available on each date and refitted representative trees separately. All methods used 57 range setting dates and 82 evaluation dates. Nine candidate evaluation months were excluded. Reading, fitting and exporting took 579 milliseconds on the hosted runner after downloading the workbooks. Each fit examined at most 120 earlier months with six inputs. The exported result replayed byte for byte. [Hosted source, method and timing checks](https://github.com/bnelabs/beacon-rust/actions/runs/46581588590)

| Method | Average error in log percent | Observations inside range | Range width in log percent |
| --- | ---: | ---: | ---: |
| No change | 0.447 | 57 of 82 | 0.415 |
| Same month last year | 0.639 | 40 of 82 | 0.192 |
| Previous change | 0.561 | 50 of 82 | 0.200 |
| Typical recent change | 0.359 | 58 of 82 | 0.254 |
| Boosted trees | 0.355 | 57 of 82 | 0.215 |

The paired intervals for the candidate's error difference were −0.118 to −0.060 against no change and −0.593 to −0.013 against previous change. Previous change was the strongest simple method in the earlier calibration. The earlier nearest-neighbour comparison had 0.354 average error and 61 of 82 observations inside range for this target and horizon. [Earlier study](multisource-forecast.md)

| Forecast origin | Observed change from next release | Boosted tree forecast |
| --- | ---: | ---: |
| March 2020 | −0.461 | +0.136 |
| April 2020 | −14.531 | +0.077 |
| May 2020 | +1.906 | +0.083 |
| June 2020 | +3.545 | +0.056 |

**Decision.** The model missed the 85% coverage requirement and the April 2020 payroll collapse. Ship the workbench as a historical comparison. Use the separate liquidity workbench for observed funding conditions. A future warning requires dated independent outcomes and a new evaluation. [Funding study](liquidity-stress.md)

## Run the workbench

On Mac, open **Models → Monthly forecast workbench** and select **Run the public payroll study**. In the browser, open **Forecast study → Monthly forecast workbench** and select the three original workbooks from the linked source pages. Both apps can replay a saved report offline.

Choose **Fit from saved sources** in the browser or **Choose from saved sources** on Mac to use your own workspace. Select a target and one to seven additional sources. This release accepts up to 50,000 observations and revisions in total. Choose the starting month and the range setting and evaluation periods. If too few earlier cutoffs have complete data, the workbench shows the missing months and leaves the error scores empty. Downloading a long current history today preserves its current receipt. A data provider's historical releases and past workspace backups can establish earlier dates. [Custom sources and receipts](custom-sources.md)

Open **Inspect an evaluation month** to see the observed value, estimated change, earlier training cases and the dates used to check each result. The signal table shows recent changes and the number of times the fitted trees used each source to split the training rows. The comparison table gives the average distance from the observed outcomes and the count inside each method's forecast range.

```sh
beacon monthly-forecast reference --workbooks production.xlsx housing.xlsx payrolls.xlsx --output payrolls.json
beacon monthly-forecast replay payrolls.json
```

**Save inputs JSON** supplies the explicitly scoped `fit_monthly_forecast` tool on Mac and `beacon_fit_monthly_forecast` in supported browsers. A local assistant with monitoring read access can choose saved source IDs using `monitor_fit_monthly_forecast`. It receives the scores and input checksum. [Assistant access](../model-tools.md)

## Release checks

The Apple Silicon build at `f540682` passed the Rust suite, numerical comparisons, benchmark checks and the packaged workflow. A fresh copy on the M1 Air ran the public study from the original downloaded workbooks and displayed the 82 evaluations and 57 covered outcomes. The CLI and local assistant reproduced the hosted result on the same inputs. The public 0.20.0 archive has SHA-256 `0d9bec6848f78ca43faf887935dadf5884779762add48fb8a3e0f9f30aaea419`. A separate arm64 runner verified the public copy and opened it in an account with no earlier BEACON workspace. [Apple Silicon build](https://github.com/bnelabs/beacon-rust/actions/runs/46582106940) · [Clean-account download check](https://github.com/bnelabs/beacon-rust/actions/runs/46584012508) · [Mac release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.20.0)

The public WebAssembly build and the Mac app independently fitted the three workbooks. Every scored month, omitted date, split count, method result and paired interval matched. Each engine verified the other's report from local files. A separate test used the same observed values with simulated receipt dates. It restored the browser workspace on Mac and matched every output from fitting the same three saved source IDs.

The hosted iPhone WebKit check fitted the original workbooks, inspected the April 2020 miss, verified the assistant result, and replayed the saved report offline. The Pixel Chromium check selected two feeds recently received by the test workspace and correctly excluded all 148 older candidate months. The iPhone comparison and signal tables fit without horizontal scrolling or wrapping numbers. The chart displays the full negative tick label. [Browser checks and public deployment](https://github.com/bnelabs/beacon-rust/actions/runs/46585163456) · [Live workbench](https://bnelabs.github.io/beacon-rust/#monthly-forecast)
