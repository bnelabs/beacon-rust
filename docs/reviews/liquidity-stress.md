# Liquidity stress review

BEACON collects official daily overnight funding data, learns what trading conditions usually look like, and marks unusual sessions on a map. Open **Liquidity stress**, select the United States, the euro area or both, and choose **Collect and train**. Use the full history to score the earliest stress windows. Export the report to replay it offline in the browser, Mac app or command line.

## Source checks

| Market | Published data and checks | Inputs to the model |
| --- | --- | --- |
| United States | New York Fed SOFR, TGCR, federal funds rate and OBFR, using separate secured and unsecured requests. Raw rates are percentages and SOFR volume is in billions of US dollars. | Secured borrowing premium, cheap-to-expensive repo spread, broad-to-tri-party repo spread, unsecured wholesale premium, trading volume change, and cheap-to-expensive federal funds spread. |
| Euro area | ECB euro short-term rate, 25th and 75th percentiles, trading volume, reporting bank count, top-five concentration and the contingency flag. Join the ECB deposit facility rate by the same date. Volume is supplied in millions of euros. | Overnight borrowing premium above or below the deposit facility rate, spread within the middle half of transactions, trading volume change, number of active banks and concentration. |

Each batch is limited to 2 MiB. Requests cover at most one calendar year. Secured US funding uses half-year batches to stay below the provider’s row limit. BEACON checks the exact identities, dates, and published units. It joins on the trading date and preserves unavailable values. It excludes a session when a required field is missing, when euro-area percentiles are out of order, or when the ECB marked the observation as a contingency calculation. Each response has its own UTC receipt and SHA-256 checksum. The exported report contains the normalized fields required for exact replay. The original response bytes are read once and then released. [New York Fed rate documentation](https://www.newyorkfed.org/markets/reference-rates/additional-information-about-reference-rates) · [ECB reference rate](https://www.ecb.europa.eu/stats/financial_markets_and_interest_rates/euro_short-term_rate/html/index.en.html) · [ECB deposit facility series](https://data.ecb.europa.eu/data/datasets/FM/FM.D.U2.EUR.4F.KR.DFR.LEV)

## Fitting and historical checks

- Volume change uses the median of the preceding 20 complete sessions. Rate differences are measured in basis points. One basis point is one hundredth of a percentage point.
- For each scored month, the earliest 252 of the preceding 312 complete sessions set the typical values and spread of each signal. The model measures the distance to the eight most similar sessions in that group. A later group of 60 sessions sets the alert threshold at the observed 97.5th percentile of scores. The model and threshold stay fixed through the scored month.
- The same dating and threshold rule applies to the benchmark using only the market's primary rate difference. The report shows both outcomes for the September 2019 US repo squeeze, the March 2020 dash for cash, the March 2023 banking stress and a comparison interval in July–August 2023. It reports missing coverage visibly. Near-quarter-end dates are labelled and remain eligible.
- A map point represents a wholesale market. Signal summaries show deviations from their earlier typical levels. They describe what changed in the data. Its scope is market-wide activity. Historical dates are checked using the series collected in this run, which can include later corrections.

The published event dates are retrospective checks of the detector. The existing BEACON 6.2.4 forecast review still requires a dated vintage archive, more markets and sealed later evaluations for a predictive claim. This detector uses a CPU and has a twelve-calendar-year input limit. High-frequency data and broader geographic coverage require additional source contracts and a larger historical evaluation. [September 2019 repo review](https://www.federalreserve.gov/econres/notes/feds-notes/what-happened-in-money-markets-in-september-2019-20200227.html) · [March 2020 market review](https://www.federalreserve.gov/publications/2020-november-financial-stability-report-borrowing.htm) · [March 2023 banking stress review](https://www.ecb.europa.eu/press/financial-stability-publications/fsr/html/ecb.fsr202305~65f8cb74d7.en.html) · [Forecast evidence](forecast-evidence.md)

Choose **Show closest earlier sessions** on a scored market card to rebuild the score from all required input signals. The view lists the dates of the eight closest earlier sessions and their distances. The command line offers the same check through `beacon liquidity explain REPORT --market us --day 2019-09-17`. It reads the saved report and verifies the result before explaining it.

## First historical run

The WebAssembly engine collected 33 bounded responses from April 2018 through December 2024 and replayed the exact result. It checked 23,177 normalized source fields and scored 2,364 later market sessions, 1,352 in the United States and 1,012 in the euro area. The earliest scored sessions were 1 August 2019 and 21 January 2021, respectively. Two US spread fields were withheld, and incomplete data or special calculations excluded 11 US dates and 3 euro-area dates. [Hosted official-data check](https://github.com/bnelabs/beacon-rust/actions/runs/46499501388)

| Historical window | Market | Scored sessions | Model alerts | One-spread rule alerts |
| --- | --- | ---: | ---: | ---: |
| September 2019 repo squeeze | United States | 3 | 3 | 3 |
| March 2020 dash for cash | United States | 5 | 5 | 4 |
| March 2020 dash for cash | Euro area | 0 | — | — |
| March 2023 banking stress | United States | 5 | 0 | 1 |
| March 2023 banking stress | Euro area | 5 | 0 | 0 |
| July–August 2023 comparison period | United States | 43 | 3 | 0 |
| July–August 2023 comparison period | Euro area | 44 | 0 | 1 |

On 17 September 2019, secured overnight borrowing was 295 basis points above the effective federal funds rate. The repo trade spread between its 99th and 25th percentiles reached 400 basis points. The detector flagged both increases alongside a wider spread among federal funds trades. Across all scored dates, the model flagged 168 of 1,352 US sessions (12.4%) and 74 of 1,012 euro-area sessions (7.3%). Of those alerts, 16 and 10 respectively fell near calendar quarter-end. The alert level comes from earlier data, and the observed rates show how often later sessions exceeded it. Estimating false-alert rates requires independently labelled quiet days.

**Release judgment.** This is a research workbench for inspecting observed wholesale funding. The historical checks show trade-offs against the one-spread rule and a clear coverage gap during the March 2023 banking episode. A forecasting review needs a separately sealed period, vintage data with release times, additional funding instruments and more independently labelled events. [Forecast evidence and release criteria](forecast-evidence.md)

## Browser verification

The public app collected the official history through 2024 on an M1 Air and reopened the saved result after a fresh Chrome launch. With networking disabled, it reproduced the 17 September 2019 alert and its signal values. The hosted browser suite checked desktop Chromium, iPhone-profile WebKit and Pixel-profile Chromium. It also verified that a downloaded report can reopen the map offline. [Public workbench](https://bnelabs.github.io/beacon-rust/#liquidity) · [Browser checks and deployment](https://github.com/bnelabs/beacon-rust/actions/runs/46501155901)

## Apple Silicon verification

The hosted arm64 run for 0.7.0 passed Rust checks, the original BEACON numerical comparisons and the solver benchmarks. A fresh package passed its archive checksum and signature checks on the M1 Air. The CLI replayed the browser report for all 2,364 market sessions with networking disabled, and its result matched field for field. A local assistant tool reproduced the September 2019 alert offline from the selected report. It refused a new collection without permission. After the permission was granted, it collected the official US and euro-area data for the selected week in March 2023. The startup probe reached the first usable frame in 451 milliseconds and used 171 MiB of settled idle memory before closing. [Hosted macOS build](https://github.com/bnelabs/beacon-rust/actions/runs/46500479066) · [Apple Silicon release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.7.0)

## Data and model review to extend coverage

- Capture each release as it arrives with its market session, provider publication time when available, and local receipt time. This lets the same backtest check the information available at an exact past date.
- Measure instruments that move differently during bank runs and collateral shortages. Compare wholesale borrowing, funding volumes, central bank borrowing and credit spreads before combining them into a score. A market's main overnight rate alone can miss stress elsewhere in its funding system.
- Check multiple methods across the same unseen periods. Include the existing one-spread rule and this nearest-neighbor detector. Compare detection by event, alerts in labelled quiet periods, time to first alert, coverage and stability near policy changes and quarter-end.
- For high-frequency collections, partition by market, source and time. Validate and aggregate chunks before calculating daily signals. Benchmark ingestion, peak memory and worker responsiveness at each larger volume. Use CPU, GPU or other accelerators according to those measurements.

### Follow-up for bank funding stress

The March 2023 review found that several banks faced severe deposit outflows while system-wide liquidity appeared ample. The Federal Reserve's archived balance sheets offer a second view. The Wednesday balance of primary credit went from USD 4.581 billion on 8 March to USD 152.853 billion on 15 March. The Fed released the higher figure on 16 March at 4:30 p.m. Eastern time. That was after the bank failures on 10 and 12 March, so it can help explain funding stress from 16 March onward. It supplies no advance warning for those failures. [May 2023 Financial Stability Report](https://www.federalreserve.gov/publications/2023-may-financial-stability-report-funding-risks.htm) · [9 March starting balance](https://www.federalreserve.gov/releases/h41/20230309/) · [16 March data and release time](https://www.federalreserve.gov/releases/h41/20230316/h41.pdf)

The candidate measure is the Wednesday level of primary credit (`WLCFLPCL`). The release also includes a weekly average, new emergency lending, and loans to banks established by the FDIC. Those have separate meanings and series. Keep each archive's observation date, release date and original units. Use the published clock time when the release supplies it. For a release known only by date, use it from the following day in an intraday or daily backtest. Check that a score before the release cannot see the higher balance. [Federal Reserve release calendar](https://www.federalreserve.gov/releases/h41/) · [Wednesday series definition](https://fred.stlouisfed.org/series/WLCFLPCL)

A bounded check on 30 November 2026 read the two archived releases and the current release directly from the Fed. Each response was under 700 KB. The Wednesday column and the primary credit row yielded the two archived balances and USD 8.886 billion for 25 November 2026. The responses omitted cross-origin permission. An eventual browser feed needs a certified copy of the selected dated records or a local companion. [Current Fed release](https://www.federalreserve.gov/releases/h41/current/)

Three earlier archived releases used fixed-width text for the same measure. The Wednesday balances were USD 4 million on 18 September 2019, USD 28.224 billion on 18 March 2020 and USD 50.768 billion on 25 March 2020. Each was published in the following day's release. The older responses were under 50 KB. Historical collection must check both the older text and the newer table and bind the value to the Wednesday column. The Fed has announced that its preformatted Data Download Program option will close in March 2027. Its replacement H.4.1 XML download was over 120 MB compressed at review. The dated releases provide a smaller source for a defined event window. [19 September 2019](https://www.federalreserve.gov/releases/h41/20190919/) · [19 March 2020](https://www.federalreserve.gov/releases/h41/20200319/) · [26 March 2020](https://www.federalreserve.gov/releases/h41/20200326/) · [Federal Reserve download transition](https://www.federalreserve.gov/data/ddp-retirement-frequently-asked-questions.htm)

The **Fed borrowing archive** accepts dated H.4.1 HTML and a portable JSON archive. Its built-in March 2023 data includes the releases on March 9, 16 and 23, with checksums of the original pages. Switch between historical publication and the archive's receipt clock. An unknown publication time becomes visible at the start of the following day in New York. The weekly change requires two consecutive Wednesday observations. The Mac app and `beacon fed-borrowing collect` can also collect named dates directly.

Compare the daily market detector, a simple weekly credit-change alert, and a joint score on the same later dates. Measure the first alert time, alerts in quiet periods and unavailable inputs. The known March 2023 episode can check the release timing and the usefulness of an explanation. Choose the settings and later test dates before fitting a joint model. Track bank deposits in a separate check with the original bank group, adjustment basis and release time. [Commercial bank release calendar](https://www.federalreserve.gov/releases/h8/) · [Forecast comparison rules](forecast-evidence.md)
