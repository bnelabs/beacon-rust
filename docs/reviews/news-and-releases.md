# News and releases review

## First source

Use the Federal Reserve Board's monetary policy feed. The Board publishes it for news readers and supplies both a time and a direct link for each release. A bounded check of its live response found 15 entries with 15 distinct links. Every entry had a headline and publication time. The app records these fields, credits the Board, and opens the original page when you select a headline. [Federal Reserve feeds](https://www.federalreserve.gov/feeds/feeds.htm) · [Board reuse policy](https://www.federalreserve.gov/disclaimer.htm)

Yahoo Finance is a candidate for wider company coverage if an authorised feed is available. Yahoo's terms require express permission for automated collection. This review did not identify documented permission for redistribution or systematic model use of its Finance headlines. The Bureau of Labor Statistics publishes separate inflation and employment feeds that can broaden official coverage. [Yahoo terms of service](https://legal.yahoo.com/us/en/yahoo/terms/otos/index.html?bt_ts=1741912561771) · [BLS feeds](https://www.bls.gov/feed/)

## What is saved

A manual refresh downloads only the defined Federal Reserve feed and saves each observed change to a headline. Each entry keeps the source's publication time and the time BEACON received that version. The workspace keeps prior versions, reads them offline, and includes them in portable backups. A version is visible only when both times are at or before the chosen cutoff. A website page stays on the source site when you open its link.

## Test whether releases improve a model

Keep clearing on the certified obligation and starting-funds data. The first forecast candidate is a release surprise, the reported number minus the expectation saved before the release. The New York Fed's GDP nowcast also uses incoming economic releases and updates its estimate as data arrives. BEACON would test a specific candidate against the same forecast with its existing inputs. [New York Fed staff nowcast](https://www.newyorkfed.org/research/policy/nowcast/)

Before a comparison, record the target, forecast date, exact release and expectation sources, data that will be excluded and the improvement needed. Use earlier dates to choose settings and a later set to judge them. Check the forecast's error and uncertainty for each series. An early warning also needs a check of missed events and false alarms at a fixed alert threshold. Keep the same time windows and missing-data treatment for both runs.

A public rate-surprise test cannot use the New York Fed's survey at the announcement time. The survey is collected before the meeting, but its results and data are published about three weeks later. A candidate for a first test is monthly inflation. The Cleveland Fed charts historical estimates made before release, and the BLS keeps original CPI releases. Check publication dates and the exact series units in both archives before freezing the input. [New York Fed survey publication schedule](https://www.newyorkfed.org/markets/market-intelligence/survey-of-market-expectations) · [Cleveland Fed historical estimates](https://www.clevelandfed.org/our-research/indicators-and-data/inflation-nowcasting) · [BLS CPI releases](https://www.bls.gov/bls/news-release/cpi.htm)

A feed downloaded today supplies today's local receipt, even for a release with an older publication time. Historical evaluation needs independent evidence that every selected release and expectation was available at the time. The current headline archive is a reading tool. It supplies no numerical inputs to clearing, forecasting or the assistant. [Forecast review](forecast-evidence.md)

## Verification

The fresh `dd40c25` app on the M1 Air fetched 15 headlines and displayed each publication and receipt time separately. A date before local receipt displayed no entries. With network access denied, the bundled command line returned zero headlines one microsecond before receipt and all 15 at the exact receipt time. A repeat refresh added zero and kept the receipts. Backup and offline restore returned identical saved releases. Hosted tests also checked edited headlines, malformed input and older workspace compatibility. [Hosted build and checks](https://github.com/bnelabs/beacon-rust/actions/runs/46427309982)
