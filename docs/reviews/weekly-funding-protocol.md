# Weekly US funding study protocol

## Question and evidence

Can the weekly Federal Reserve balance add useful information to a US wholesale funding stress review? The study measures contemporaneous detection. The review clock is the start of Saturday in New York, after the market week ending Wednesday. Each method sees the same weeks. The main liquidity workbench continues to score daily activity. [Daily funding study](liquidity-stress.md)

Collect New York Fed overnight rate and volume data for 3 April 2018 through 31 October 2026. Use the official Federal Reserve release calendar to collect H.4.1 archives over the same dates. Use only the first recorded Wednesday primary credit balance for each week, in millions of US dollars. Retain the original publication time where the release prints it and the archive receipt separately. Where only the Eastern publication date is known, count the release from the start of the following Eastern day. A release after the weekly cutoff leaves the week unavailable. The seven-day difference requires a consecutive prior Wednesday with a balance public by the cutoff. [Fed release calendar](https://www.federalreserve.gov/releases/h41/) · [New York Fed rates and publication timing](https://www.newyorkfed.org/markets/reference-rates/additional-information-about-reference-rates)

Join daily market records by trading date, from Thursday through Wednesday. Keep the highest value in the week for each rate premium and rate spread, and the largest absolute volume move with its original sign. The volume move uses the earlier 20 complete sessions as its reference. Require at least three complete sessions and preserve other weeks as unavailable. Daily rates come from the history available when collected. It can include provider corrections. The study preserves the Fed's dated borrowing releases and does not reconstruct every revision of the overnight rates.

## Comparisons frozen before the run

Use the first 52 of the preceding 78 complete weeks for fitting. Use the following 26 weeks to set the alert level. Require those 78 weeks within the previous 91 weeks. Each method alerts above the second-highest score in its same 26 calibration weeks. Equal scores are inside the range. Each week's fit uses earlier weeks. Settings remain fixed across the chronological study, with the last period starting 8 January 2025 and ending 28 October 2026.

| Method | Inputs and score |
| --- | --- |
| Repo-rate rule | Absolute distance of the week's highest SOFR premium over the federal funds rate from its earlier median, in units of its usual spread. |
| Fed borrowing rule | Upward distance of the weekly change in `ln(1 + borrowing in billions of US dollars)` from its earlier median. The unit floor is 0.05. |
| Funding markets | Six weekly versions of the daily funding signals. The score is the distance to the eight most similar fitting weeks using the same robust scaling as the daily model. |
| Funding markets and Fed borrowing | The same method with the additional weekly change in Fed borrowing. |

Use the earlier median and median absolute deviation multiplied by 1.4826. Keep the six existing market floors and use the same 0.05 floor for the borrowing signal in both methods. For the two nearest-neighbor scores, average squared distances across all signals and all eight comparison weeks before taking the square root.

## Dates and interpretation

- Check the September 2019 repo squeeze, the March 2020 dash for cash, and the March 2023 banking episode in the earlier period. Report unavailable windows. The documented dates are 16–18 September 2019, 16–20 March 2020 and 10–23 March 2023. [2019 Federal Reserve study](https://www.federalreserve.gov/econres/notes/feds-notes/what-happened-in-money-markets-in-september-2019-20200227.html) · [March 2020 Federal Reserve review](https://www.federalreserve.gov/publications/2020-november-financial-stability-report-borrowing.htm) · [March 2023 Federal Reserve review](https://www.federalreserve.gov/publications/2023-may-financial-stability-report-funding-risks.htm)
- Compare 2–16 April 2025, when the Office of Financial Research described repo and other money markets as functioning through increased Treasury volatility. Look separately at 24 September through 31 December 2025 as a pressure comparison. The New York Fed describes firmer overnight funding in late 2025 while markets continued operating. Weeks intersect a window when one of their Thursday-to-Wednesday dates is inside it. [OFR 2025 report](https://www.financialresearch.gov/annual-reports/2025-annual-report/) · [New York Fed open market operations review](https://www.newyorkfed.org/medialibrary/media/markets/omo/omo2025-pdf.pdf)
- Publish dates and sizes of fitting, calibration and scored samples. For each period and episode show the number of eligible and scored weeks, alert counts and the first observed alert time for each comparison. Report gaps by missing market, missing release, delayed release, missing prior week or insufficient history. Keep the original input digests and a replayable research result.
- The December 2025 reference supplies a pressure comparison. It and the earlier cases give a small event sample. The release decision follows the independently labelled event, lead-time, coverage and false-alert criteria for the separate forecasting review. [Forecast release criteria](forecast-evidence.md)

## Executed comparison

The hosted collection checked 448 dates from the Board's calendar and verified a balance for every Wednesday from 4 April 2018 through 28 October 2026. The Board supplied 54 usable publication times. Cases with a revised cover page or an inconsistent time zone retain a note and use the conservative clock. The calendar links for 28 November 2019 and 14 May 2020 point to pages with a later printed date. An independent comparison matched all 448 balances to the current FRED copy of the same Wednesday series. This checks the values and grain. The Board's dated pages remain the source for release timing. [Archived inputs](../../fixtures/primary-credit/README.md) · [Thanksgiving 2019 release](https://www.federalreserve.gov/releases/h41/20191128/) · [Revised May 2020 release](https://www.federalreserve.gov/releases/h41/20200514/) · [FRED series](https://fred.stlouisfed.org/series/WLCFLPCL)

The comparison scored 363 of 448 weeks. The volume calculation's initial history left five weeks without enough complete trading days. An additional 78 weeks supplied the early fitting and calibration history. Two December releases came after the weekly cutoff. The later evaluation scored 94 of 95 weeks. The report replayed exactly, and a separate check recomputed the borrowing change, alert comparisons and counts from the report's rows. [Hosted source and result verification](https://github.com/bnelabs/beacon-rust/actions/runs/46538188128)

| Window | Weeks scored | Repo-rate rule | Fed borrowing rule | Funding markets | Markets and Fed borrowing |
| --- | ---: | ---: | ---: | ---: | ---: |
| Earlier history | 269 of 353 | 23 | 23 | 41 | 33 |
| Later evaluation | 94 of 95 | 8 | 5 | 8 | 9 |
| September 2019 repo stress | 0 of 1 | — | — | — | — |
| March 2020 dash for cash | 2 of 2 | 0 | 2 | 1 | 1 |
| March 2023 banking stress | 3 of 3 | 2 | 1 | 1 | 1 |
| April 2025 comparison | 3 of 3 | 1 | 0 | 0 | 0 |
| Late 2025 repo pressure | 14 of 15 | 5 | 1 | 6 | 6 |

Counts show weeks flagged. The combined model first flagged the late-2025 pressure window at the 27 September check, the same date as the borrowing rule and three weekly checks before the market model. All four methods flagged the week ending 15 March 2023 at the 18 March check. Primary credit had risen by USD 148.272 billion over the prior Wednesday. The release was already public at the check, and the bank failures had already occurred.

**Readiness.** The combined model adds context for a weekly historical review. This comparison covers too few independently labelled episodes and quiet weeks to establish better advance warning, accuracy or a false-alert rate. The separate forecasting release criteria remain open. [Forecast evidence](forecast-evidence.md)

### Reproduce the study

```sh
beacon liquidity fit --market us --from 2018-04-03 --through 2026-10-31 --output funding.json
beacon liquidity compare-weekly funding.json --fed-borrowing fed-2018-2026.json --output weekly.json
beacon liquidity replay-weekly weekly.json
```

Load the same two JSON inputs in the browser or select the corresponding reports in **Liquidity stress** on Mac. The New York Fed supplies the reference rates. Its data terms apply to the funding inputs and their use. [Browser workbench](https://bnelabs.github.io/beacon-rust/#weekly-funding) · [New York Fed data terms](https://www.newyorkfed.org/privacy/termsofuse.html)

The public WebAssembly build collected the original market data on an M1 Air, saved its 363-week result and reopened it with networking disabled. The displayed March 2023 week reproduced the dated borrowing change and all four scores. The 0.11.0 Mac bundle replayed every field in the browser export offline. The Mac's local assistant also repeated the comparison with the files selected at launch. [Browser checks and deployment](https://github.com/bnelabs/beacon-rust/actions/runs/46539758854) · [Tested Mac bundle](https://github.com/bnelabs/beacon-rust/actions/runs/46538188052)
