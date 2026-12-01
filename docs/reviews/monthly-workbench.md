# Monthly forecast workbench

## Rules set before fitting

The workbench predicts one month's change in a chosen target. Its first research comparison uses US payroll employment as the target and combines payrolls, industrial production and housing starts. Use the original Philadelphia Fed monthly workbooks with historical releases. Begin with January 2004 observations. Set forecast ranges on origins from January 2014 through September 2018. Evaluate origins from January 2019 through July 2026. Print the original workbook hashes and any missing forecast months. [Philadelphia Fed archive](https://www.philadelphiafed.org/surveys-and-data/real-time-data-research/real-time-data-set-full-time-series-history)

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
