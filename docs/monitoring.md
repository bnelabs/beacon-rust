# Monitoring

Open **Monitoring** and select **Refresh sources** to fetch from the configured providers. The native app opens the last verified records from its local store. It contacts a provider when you request a refresh or when a schedule is due. If a provider fails or changes its metadata, the card shows the failed check and keeps the prior verified data.

A card shows its latest available value, units, period, and freshness. Each card’s details show source and terms, the full series identity, observations and revision numbers, the certificate, and a local threshold rule. Enter an exact UTC cutoff to inspect an earlier vintage. An observation appears after its known publication time, local receipt and certification. A rule is evaluated when the latest visible record has a value within the freshness window.

Open **Provider checks** in the series details to see which checks finished by the cutoff. A verified check records the dates requested, the response checksum, how many periods were reported, how many had blank values, and how many were new or revised. A repeated response can therefore have its own receipt while the observations retain their first receipt. A failed check keeps its outcome and requested dates alongside earlier checks. The workspace keeps up to 512 finished checks per series. Older workspaces retain their single saved check with the fields available at the time.

Search for **ECB bank** in Monitoring or the browser's source catalogue. The three quarterly ratios cover the banks under direct ECB supervision at the highest reporting level. The group can change over time. A quarter end dates the measurement. The source API leaves per-row publication times blank, so BEACON keeps the local time it first received and certified the value. [Series and checks](reviews/ecb-supervision.md)

## Automatic refresh and alert history

Open a series’ details and choose **Automatic refresh**. Keep the workspace open for checks to run. The first check is due when you enable the schedule, then the interval starts again after each finished check. Reopening after missed checks starts one current check. A check interrupted by a quit can be retried after two minutes.

Set a threshold in the series’ published units. When a fresh certified value reaches the threshold, **Alert history** records the value, rule, revision, time and response checksum. A value that stays past the threshold keeps its existing alert. A new alert can be recorded after a fresh value has moved back across the threshold. A failed check or missing release keeps the episode open. Earlier cutoffs filter recorded alerts by the time BEACON raised them. The series settings describe the current schedule and rule.

## Pinned feeds

| Feed | Contract | Unit | Freshness window |
| --- | --- | --- | --- |
| `nyfed-overnight-rrp` | Accepted Treasury amounts in completed overnight reverse repo operations, by operation date | Billions of US dollars | 7 calendar days |
| `fred-rrp` | `RRPONTSYD`, daily and unadjusted, saved history | Billions of US dollars | 7 calendar days |
| `ecb-estr` | `EST.B.EU000A2X2A25.WT`, business day | Percent | 7 calendar days |
| `ecb-bank-lcr` | Liquidity coverage, ECB-supervised significant institutions, quarter end | Percent | 180 calendar days |
| `ecb-bank-cet1` | Common Equity Tier 1 capital ratio, same population, quarter end | Percent | 180 calendar days |
| `ecb-bank-npl` | Non-performing loans ratio excluding cash balances at central banks and other demand deposits, same population, quarter end | Percent | 180 calendar days |
| `bis-credit-ratio` | `BIS:WS_CREDIT_GAP(1.0)/Q.US.P.A.A`, quarterly | Percent of GDP | 240 calendar days |
| `bis-credit-gap` | `BIS:WS_CREDIT_GAP(1.0)/Q.US.P.A.C`, quarterly | Percentage points | 240 calendar days |
| `nyfed-sofr` | `SOFR/percentRate`, business day | Percent | 7 calendar days |
| `nyfed-sofr-99` | `SOFR/percentPercentile99`, business day | Percent | 7 calendar days |
| `nyfed-effr` | `EFFR/percentRate`, business day | Percent | 7 calendar days |
| `nyfed-obfr` | `OBFR/percentRate`, business day | Percent | 7 calendar days |
| `boe-bank-rate` | `IUDBEDR`, daily Bank Rate | Percent | 7 calendar days |
| `boe-sonia` | `IUDSOIA`, daily sterling overnight rate | Percent | 7 calendar days |
| `bls-cpi` | `CUUR0000SA0`, monthly US consumer prices, before seasonal adjustment | Index, 1982–84 = 100 | 65 calendar days |
| `fdic-chase-deposits` | `CERT:628/DEPDOM`, quarterly domestic deposits | Billions of US dollars | 190 calendar days |
| `world-bank-us-bank-credit` | `WDI:2/USA/FD.AST.PRVT.GD.ZS`, annual US bank credit to the private sector | Percent of GDP | 730 calendar days |
| `cftc-treasury-net-short` | `TFF:FUTURES_ONLY/043602/LEVERAGED_MONEY/SHORT_MINUS_LONG`, 10-year Treasury futures | Contracts | 14 calendar days |
| `imf-us-household-debt` | `GDD:HH_ALL/USA`, annual US household debt across all instruments | Percent of GDP | 900 calendar days |

The freshness windows are explicit review rules. They measure age from the latest visible period with a value. The provider publication time is unknown for these response formats. BEACON records the local first-seen and certification times. Discovery starts with 45 days for daily series and 730 days for BIS and consumer prices. Incremental refresh overlaps recent periods to capture revisions, up to the same bounds. Exact source identification and the unit rules for each source apply before a response can change the cache. Use **Find a rate or indicator** to locate a source by name or code.

Choose **Overnight reverse repos** to see how much cash the Federal Reserve accepted against Treasury securities. The New York Fed publishes operation results in US dollars. BEACON checks the accepted amounts against each operation's total, adds the eligible Treasury amounts by operation date, and displays billions of US dollars. A reported zero is a value. A day without a reported qualifying operation has no observation. The publication time of the daily total stays unknown. The local cutoff uses the time BEACON received and certified the value. [New York Fed operation results](https://www.newyorkfed.org/markets/desk-operations/reverse-repo) · [Data API](https://markets.newyorkfed.org/static/docs/markets-api.html) · [Terms](https://www.newyorkfed.org/privacy/termsofuse)

**FRED reverse repos (saved history)** opens the existing `RRPONTSYD` records under their original identity. Current FRED API terms restrict storing and caching its responses, so the original connection is available for viewing saved records. The New York Fed feed supports fresh collection and offline storage under its own terms. [FRED API terms](https://fred.stlouisfed.org/legal/) · [Monitoring review](reviews/monitoring.md)

ECB and BIS use fixed, unauthenticated HTTPS endpoints. BEACON checks the identity and unit codes in their CSV rows and certifies public observations. The BIS ratio and gap stay separate even for the same country and quarter. The bundled fixtures follow the provider schemas and contain synthetic values. [ECB series](https://data.ecb.europa.eu/data/datasets/EST/EST.B.EU000A2X2A25.WT) · [BIS ratio](https://data.bis.org/topics/CREDIT_GAPS/BIS%2CWS_CREDIT_GAP%2C1.0/Q.US.P.A.A) · [BIS gap](https://data.bis.org/topics/CREDIT_GAPS/BIS%2CWS_CREDIT_GAP%2C1.0/Q.US.P.A.C)

The New York Fed feeds use the provider's current, unauthenticated Markets Data API. The reported overnight rate and the 99th percentile are distinct fields and histories. The date in a rate record describes trades. BEACON keeps when it received the record separately, including for revisions. [New York Fed API](https://markets.newyorkfed.org/static/docs/markets-api.html) · [Rate publication details](https://www.newyorkfed.org/markets/reference-rates/additional-information-about-reference-rates) · [Terms for reference rates](https://www.newyorkfed.org/markets/reference-rates-terms-of-use)

The Bank of England feeds use its public database CSV. Bank Rate shows the policy setting. SONIA shows the rate on eligible unsecured overnight sterling transactions. The freely available SONIA database feed has a delay, and BEACON displays the date of the underlying rate and its separate local receipt. Attribution travels with the contract and appears in the series details. [Bank Rate](https://www.bankofengland.co.uk/boeapps/database/Bank-Rate.asp) · [SONIA data and publication schedule](https://www.bankofengland.co.uk/statistics/details/further-details-about-wholesale-interbank-sterling-market-data) · [Bank of England data terms](https://www.bankofengland.co.uk/legal)

US consumer prices use the US city average for all items and urban consumers, before seasonal adjustment. Each value is an index level with 1982–84 equal to 100. BEACON dates each observation at its month end and records missing releases as unavailable. It requests up to three calendar years per call and uses the results inside the monitoring window. [BLS series code](https://www.bls.gov/cpi/factsheets/cpi-series-ids.htm) · [Index base and units](https://www.bls.gov/help/column.htm) · [BLS public data API](https://www.bls.gov/developers/api_signature.htm)

FDIC domestic deposits use one insured bank's certificate number. BEACON checks the FDIC's echoed request, row totals, institution and quarter-end dates. It converts amounts in thousands of US dollars to billions for display and thresholds. Initial collection covers 1,100 calendar days and refresh overlaps up to 365 days before the most recent period. [FDIC BankFind](https://banks.data.fdic.gov/bankfind-suite/bankfind/details/628) · [FDIC API and reporting units](https://api.fdic.gov/banks/docs/)

The World Bank series measures US bank credit to the private sector in World Development Indicators. BEACON checks the country, indicator, unit label, page totals and years. It uses December 31 as the annual observation label and keeps any reported nulls. Initial collection covers about ten years and refresh overlaps up to two years before the most recent period. The source response's dataset update date gives no exact release time for a row. [World Bank series and licence](https://data.worldbank.org/indicator/FD.AST.PRVT.GD.ZS?locations=US) · [Indicators API](https://datahelpdesk.worldbank.org/knowledgebase/articles/898599-indicator-api-queries)

The Office of Financial Research feeds show the amount of repo funding outstanding overnight or open-ended, and the amount outstanding in contracts with an initial term beyond 30 days. Choose a preliminary or final series in **Monitoring**. The browser also finds all four under **Data sources** when you search for **OFR**. The figures cover one centrally cleared US repo market and use billions of US dollars. A cutoff shows the edition verified by the workspace at that time. [Scope, publication timing and review](reviews/ofr-repo.md)

## CLI

```sh
beacon monitor status
beacon monitor refresh --feed nyfed-overnight-rrp
beacon monitor refresh --feed ecb-estr
beacon monitor refresh --feed fdic-chase-deposits
beacon monitor refresh --feed world-bank-us-bank-credit
beacon monitor refresh --feed ofr-repo-over-30d
beacon monitor status --feed ecb-estr --cutoff 2026-11-30
beacon monitor threshold ecb-estr --above 3
beacon monitor threshold ecb-estr --clear
beacon monitor schedule ecb-estr --every-hours 6
beacon monitor schedule ecb-estr --off
```

## News and releases

Open **Monitoring** → **News and releases** and select **Refresh releases**. The Federal Reserve Board's official feed provides each headline, link and publication time. BEACON records when it first received that version. Refreshing again preserves that first receipt when the headline is unchanged. Saved headlines open without connecting to the provider, and they are included in workspace backups.

```sh
beacon --db workspace.redb news refresh
beacon --db workspace.redb news status
beacon --db workspace.redb news status --cutoff 2026-01-30
```

A cutoff uses both times. A release published before the cutoff stays out of that view if BEACON first received it later. [Federal Reserve feed directory](https://www.federalreserve.gov/feeds/feeds.htm) · [Source choice and research review](reviews/news-and-releases.md)

### Treasury futures positioning and household debt

The CFTC series takes leveraged funds’ short contracts minus long contracts in 10-year Treasury note futures on the Chicago Board of Trade. A positive value means the group holds more contracts short than long. BEACON verifies the futures-only report, contract code, exchange, observation date, and whole position counts against total open interest. The first fetch covers 120 days, and later fetches overlap 28 days. The observed date is the date of the positions. The API does not supply a publication time for each row, so BEACON records that time as unknown and uses its own receipt for cutoff checks. [CFTC futures-only report](https://publicreportinghub.cftc.gov/Commitments-of-Traders/TFF-Futures-Only/gpe5-46if) · [CFTC release schedule](https://www.cftc.gov/MarketReports/CommitmentsofTraders/ReleaseSchedule/index.htm)

The IMF series uses US household debt across all debt instruments. DataMapper supplies a panel of countries, and BEACON takes the USA series under the exact indicator and unit. It uses annual period-end labels, retains unavailable values, and admits years through the last historical year in that release. For the September 2025 Global Debt Database, the IMF shows 2024 as historical. This field is interpreted for this specific series. [IMF series](https://www.imf.org/external/datamapper/HH_ALL@GDD/USA) · [Global Debt Database](https://www.imf.org/external/datamapper/datasets/GDD) · [Data usage terms](https://www.imf.org/en/About/copyright-and-terms)
