# BEA output and income release history

The Bureau of Economic Analysis (BEA) publishes estimates of US gross domestic product (GDP) and gross domestic income (GDI). Later releases can change the figures for the same quarter. The quarterly Vintage History workbook preserves what each release reported. [Official workbook and GDP series](https://www.bea.gov/data/gdp/gross-domestic-product)

## What BEACON checks

The import opens the worksheet named **Vintage History** and checks the four columns and their units. It keeps GDP and GDI in billions of current US dollars and real growth as a percent change from the preceding quarter at an annual rate. Missing values stay empty. BEACON keeps the publisher's note when an income figure was unavailable or GDP remained unchanged. [BEA release method and tables](https://www.bea.gov/news/2024/gross-domestic-product-first-quarter-2024-second-estimate-and-corporate-profits)

The archive identifies an estimate by its quarter and release date. A new release adds a row. Importing the same figures again preserves their original receipt and source checksum. A copy that changes an already saved quarter and release date fails the whole import, so the earlier history remains usable. The workbook as published supplies only one date for that estimate. A revised file with the same date would require separate evidence for when its correction became public.

The Mac fetches the original workbook. The browser can import it from a file or refresh a checked copy hosted with the app. The hosted copy contains only normalized estimates, dates, notes and checksums. It carries the time GitHub CI read the workbook. The browser adds its own receipt time when it saves the data. The two clocks remain distinct during backup and restore. [BEA data reuse policy](https://www.bea.gov/about/policies-and-information/linking)

## Check a revision one second apart

Use **Monitoring → US output and income** on Mac or **Data sources → GDP release history** in the browser. Refresh the workbook, select quarter `2024Q1`, then set **Known by** to `2024-05-30T12:29:59Z`. At that cutoff, the first estimate reports **1.6%** annualized real GDP growth. At `2024-05-30T12:30:00Z`, the second estimate becomes visible and reports **1.3%**. Both BEA announcements give the publication time. [April 25 advance estimate](https://www.bea.gov/news/2024/gross-domestic-product-first-quarter-2024-advance-estimate) · [May 30 second estimate](https://www.bea.gov/news/2024/gross-domestic-product-first-quarter-2024-second-estimate-and-corporate-profits)

When the workbook supplies a release date alone, BEACON uses the following midnight in New York for the public clock. A date typed into **Known by** means the end of that day in UTC. Switch to **Workspace receipt** to see whether this particular workspace had received the figures at the cutoff.

Leave the quarter blank to get the latest estimate available for every quarter. The JSON and CSV include the cutoff, times, units and checksum. Native and browser backups keep the full archive, including estimates beyond the currently selected cutoff. This is an input for historical analysis. A forecast using the archive still needs its own comparison on later data. [Forecast review](forecast-evidence.md)

## Verification and release

The published workbook reviewed on 1 December 2026 contained 1,079 estimates across 99 quarters, from 2002Q1 through 2026Q3. An independent worksheet read matched every date, stage, figure and note in the checked copy. It found 121 estimates with neither income figure, 17 with income levels but without income growth, and 142 notes that GDP stayed unchanged or was unavailable for revision. The workbook SHA-256 was `2f3c79acb66771581d8a428cf4e8fe9225d12f0942bceeac7c1f219c1bb7a858`. The 2026Q3 second estimate reported 4.3% annualized real GDP growth. [Source workbook and current release](https://www.bea.gov/data/gdp/gross-domestic-product)

The fresh Apple Silicon bundle collected all 1,079 estimates on an M1 Air. Reimporting the original workbook with networking denied added zero records and preserved the checksum. The cutoff showed 1.6% one second before the revision and 1.3% at publication. The receipt clock returned zero records for the 2024 cutoff. The CLI saved CSV and JSON, restored the workspace offline and reproduced the selected JSON field for field. The local assistant returned the same dated view with networking denied and rejected a refresh from a read-only connection. [Apple Silicon checks](https://github.com/bnelabs/beacon-rust/actions/runs/46556897784) · [Public release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.15.0) · [Clean-account launch](https://github.com/bnelabs/beacon-rust/actions/runs/46558307364)

The Mac window displayed 4.3% for 2026Q3 in the latest view. Entering the two 2024 cutoffs in the app showed the advance estimate first and added the second estimate at publication. Switching to the receipt clock hid both 2024 estimates. The verification window was closed.

The Mac restored a backup from the WebAssembly engine with all 1,079 estimates, original receipts and the same archive checksum. The WebAssembly engine also verified the Mac's backup and reproduced its selected view offline. [Shared parser and cutoff checks](https://github.com/bnelabs/beacon-rust/actions/runs/46557715294)

The iPhone-profile WebKit run refreshed the checked copy and reopened the history offline. It compared both publication cutoffs, imported the original workbook without changing the receipt, checked CSV and JSON exports, and restored a browser backup into a fresh workspace. The phone layout fit the viewport. **Ready for the development release.** [Published browser checks](https://github.com/bnelabs/beacon-rust/actions/runs/46558361843)
