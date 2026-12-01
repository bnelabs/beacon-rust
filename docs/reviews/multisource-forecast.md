# Forecast study across three indicators

## Protocol set before fitting

Use the Philadelphia Fed's monthly archives for total industrial production (IPT), US housing starts (HSTARTS), and nonfarm payroll employment (EMPLOY). All three source levels are seasonally adjusted. The study asks how much each indicator grows over one or three months. Treat an archive as available at the end of its named month. A workbook can be collected today while carrying snapshots of older values. Keep its receipt and file checksum alongside the archive months. [Industrial production](https://www.philadelphiafed.org/surveys-and-data/real-time-data-research/ipt) · [Housing starts](https://www.philadelphiafed.org/surveys-and-data/real-time-data-research/hstarts) · [Payroll employment](https://www.philadelphiafed.org/surveys-and-data/real-time-data-research/employ)

| Purpose | Months |
| --- | --- |
| Read archive snapshots | January 2004 to October 2026 |
| Set the error range and choose the strongest comparison | January 2014 to September 2018 |
| Evaluate fixed methods on later dates | January 2019 to July 2026 |

The named forecast month is the month whose archive supplies the inputs. The latest expected observation is one month earlier. For a forecast made from the June archive, the one-month outcome is the change from May to June in the July archive. The three-month outcome is the change from May to August in the September archive. Calculate both values for an outcome from that same later archive. This avoids mixing index bases across revisions. Use 100 times the log ratio of the ending to starting level, in log percent. Report errors and range widths in the same units. A missing scheduled observation or archived label excludes that case. Use the same dates across all methods for a given indicator and horizon. [Archive structure](https://www.philadelphiafed.org/surveys-and-data/real-time-data-research/real-time-data-set-for-macroeconomists) · [Philadelphia Fed release-value notes](https://www.philadelphiafed.org/-/media/FRBP/Assets/Surveys-And-Data/real-time-data/data-files/documentation/documentation_first_second_third_release_values.pdf)

The candidate matches on six inputs. For each of the three indicators, use its latest one-month and three-month growth from the current archive. Use the preceding 120 origin months as the fitting window. An earlier case can enter the fit only once its scheduled outcome archive is available. Require at least 60 complete training cases. Divide each feature difference by the fitting window's median absolute deviation, with a floor of 0.05 log percentage points. Choose the 12 smallest sums of absolute scaled differences. Break ties by earlier month. The forecast is the median of those 12 historical outcomes. [Multivariate nearest-neighbour forecasting](https://doi.org/10.1016/0169-2070(94)90002-7)

Compare five methods on identical dates.

| Method | Rule |
| --- | --- |
| Last level | Zero growth over the horizon. |
| Same months last year | Use growth over the same calendar months a year earlier from the current archive. |
| Previous change (AR(1)) | Fit next month's growth to the previous month using consecutive first-release growth pairs from the same 120-month window. Require 60 pairs. Limit the slope to −0.98 through +0.98. Add the iterated one-month forecasts for three months. |
| Typical recent change | Multiply the median available first-release one-month growth in the fitting window by the horizon. |
| Similar earlier conditions | Use the 12 matched historical outcomes described above. |

Use prior forecast errors to set a fixed 90% range separately for each method, indicator and horizon. Select the ceiling of 0.90 times the calibration count plus one in the sorted absolute errors, capped at the available count. Report later coverage, average width, point error and the paired error difference against last level, previous change and the lowest-error comparison in calibration. Break calibration ties by the order above. Use 1,024 fixed-seed paired bootstrap draws of six-month calendar blocks for the 95% intervals. Report missing dates and the fitting receipt behind each result. Require at least 24 calibration cases and 48 later cases. The retrospective gate requires better error than all three pinned comparisons, with the upper paired interval below zero, and coverage of at least 85%. An operational forecast still requires a separately sealed later comparison. A crisis-warning claim requires the independent event, lead time and false-alarm checks. [Forecast release criteria](forecast-evidence.md)

The study reads the original workbooks from the publisher or local copies selected by the operator. Public verification retains the source hashes and aggregate evidence. [Publisher terms](https://www.philadelphiafed.org/about-us/privacy-notice)

## Frozen archival results

The study verified 274 archive columns for each indicator. The independent check reconciled every retained level with the original workbooks, recomputed sample forecasts and all point errors and range counts, and checked the training dates for every scored case. The hosted parse, fit and export took 355 ms after the three files had arrived. The archived report replayed byte for byte. [Hosted source and method check](https://github.com/bnelabs/beacon-rust/actions/runs/46571801586)

| Indicator | Horizon | Later dates | Typical earlier conditions error | Best simple rule error on later dates | Candidate range coverage | Candidate range width |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Production | 1 month | 82 | 0.808 | 0.805 | 63 of 82 | 1.679 |
| Production | 3 months | 81 | 1.730 | 1.657 | 62 of 81 | 3.179 |
| Housing starts | 1 month | 82 | 7.079 | 7.142 | 73 of 82 | 28.207 |
| Housing starts | 3 months | 80 | 9.979 | 9.731 | 59 of 80 | 24.894 |
| Payroll employment | 1 month | 82 | 0.354 | 0.446 | 61 of 82 | 0.260 |
| Payroll employment | 3 months | 81 | 0.915 | 1.174 | 50 of 81 | 0.563 |

Errors and widths use log percent. The best simple rule column describes the later period. The release check selects its strongest simple comparison using only the earlier calibration period. At both payroll horizons, the candidate reduced point error against all required comparisons with paired intervals below zero. Its intervals were too narrow for the preset coverage requirement. At one month for housing, the point result led the five methods and the range contained 73 of 82 outcomes. The paired interval included zero. The aggregate evidence contains all five methods, the source hashes and the paired intervals. [Aggregate evidence](https://github.com/bnelabs/beacon-rust/actions/runs/46571801586)

**Decision.** Ship an archived research workflow. None of the six indicator and horizon pairs met the complete retrospective gate. The data and scores leave a separate prospective evaluation open. [Forecast criteria](forecast-evidence.md)

## Reproduce on Mac or in the browser

Open **Models → Forecasts across three indicators** on Mac. Use **Run official study** to fetch the selected publisher workbooks or choose copies you already downloaded. In the browser, open **Forecast study** and select the three original monthly workbooks linked on that page. Save the JSON to inspect and replay the same study offline.

```sh
beacon forecast-study run --workbooks production.xlsx housing.xlsx payrolls.xlsx --output research.json
beacon forecast-study replay research.json
```

The connected assistant accepts the JSON `input` object attached to a study report. It returns the coverage, method errors, uncertainty and source receipts. Local agents use `fit_forecast_study` and browser agents use `beacon_fit_forecast_study`. The browser's **Save input JSON** button makes a file with that exact input object.
