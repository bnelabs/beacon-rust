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
