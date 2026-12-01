<img src="assets/beacon-mark.png" alt="BEACON Rust logo" width="84">

# BEACON Rust

Check financial data, see what was known on a chosen date, and test how losses move between institutions. Rust runs the calculations on your Mac or in your browser through WebAssembly. Reports carry the inputs and settings needed to reproduce the result.

[Download for Apple Silicon](https://github.com/bnelabs/beacon-rust/releases/latest/download/BEACON-macos-arm64.zip) · [Open the browser app](https://bnelabs.github.io/beacon-rust/) · [Browser feature status](https://github.com/bnelabs/beacon-rust/blob/codex/browser-wasm/web/README.md)

> **Work in progress.** Expect some bugs and incomplete workflows while BEACON 6.2.4 is migrated. [Changelog](CHANGELOG.md) · [Migration progress](docs/milestone-reviews.md)

![The isolation forest flags the 17 September 2019 US repo squeeze on the funding map and shows how each signal changes the score](assets/screenshots/funding-isolation.jpg)

<details>
<summary>More screenshots from the browser and earlier macOS build</summary>

**March 2023 funding freeze study**

![BEACON in a browser showing the March 2023 funding freeze by banking system, with USD 154.72 billion unpaid and four report formats](assets/screenshots/browser-study.png)

**SEC company filings**

![Three JPMorgan Chase filings in the browser with report periods, first receipt dates, and the option to open a company source file](assets/screenshots/browser-filings.png)

**U.S. bank failures**

![The browser shows California’s two 2023 closures on the FDIC map, with the Silicon Valley Bank record expanded](assets/screenshots/browser-fdic-failures.jpg)

**US repo balances**

![The browser on an iPhone shows the preliminary overnight and open repo balance, its date and the release selector](assets/screenshots/browser-ofr-repo-iphone.jpg)

**US funding model comparison**

![The funding map compares two forests on the same US trading sessions and shows which signals change the results](assets/screenshots/browser-repo-model.jpg)

**Funding shock check on a phone**

<img src="assets/screenshots/browser-funding-shock-iphone.png" alt="The September 2019 funding test shows the observed and separate scores within range and the combined three-session change above the alert level" width="360">

**Recover a funding collection on a phone**

<img src="assets/screenshots/browser-funding-recovery-iphone.png" alt="During a simulated ECB outage, the funding form offers a retry or training with the verified US data" width="360">

**Fed borrowing archive**

![The March 16, 2023 Fed release showing the publication time, USD 152,853 million balance and the change from the prior Wednesday](assets/screenshots/browser-fed-borrowing.jpg)

**ECB bank supervision**

![The phone browser shows the ECB's 154.91% liquidity coverage ratio for June 2026 and explains which banks it covers](assets/screenshots/browser-ecb-supervision-iphone.jpg)

**US output and income**

![The iPhone browser shows both the 1.3% second estimate and 1.6% advance estimate for first-quarter 2024 GDP](assets/screenshots/browser-bea-iphone.jpg)

**Weekly US funding comparison**

![Weekly funding comparison for 363 scored weeks, with four method results and the US map for the week ending March 15, 2023](assets/screenshots/browser-weekly-funding.jpg)

**UK overnight funding**

![The phone browser shows the UK map on 28 September 2022 and the effect of each of the five sterling signals on the forest score](assets/screenshots/browser-sterling-iphone.jpg)

**Three-indicator forecast study**

![An iPhone view compares five payroll forecasts over 81 later dates and shows that the selected range covered 50 outcomes](assets/screenshots/browser-forecast-iphone.jpg)

**Monthly forecast workbench**

![The iPhone workbench compares five payroll forecasts on 82 later months and shows that the trees missed the April 2020 collapse](assets/screenshots/browser-monthly-forecast-iphone.jpg)

**Your data sources**

![An iPhone view shows 34 saved Treasury Bills dates, no blank values and the latest monthly rate of 4.014 percent](assets/screenshots/browser-custom-source-iphone.jpg)

**European bank holdings**

![The portfolio calculation on a phone with separate inputs and result exports, six retained banks, seven missing positions, and the French holdings threshold](assets/screenshots/browser-portfolio-iphone.jpg)

**Clearing on Apple Silicon**

![BEACON clearing the fictional three-bank dataset on Apple Silicon, with USD 14 unpaid and zero remaining calculation error](assets/screenshots/clearing.jpg)

**Guide and About**

![The BEACON Guide with the offline example and the development notice](assets/screenshots/guide.jpg)

**Price fitting**

![The sample price fit with errors on later sales and expanded training details](assets/screenshots/price-fit.jpg)

**Hugging Face**

![The optional Hugging Face connection with a public model and serving provider selected, and an empty token field](assets/screenshots/connections.jpg)

</details>

## Use in a browser

1. Open the [public app](https://bnelabs.github.io/beacon-rust/) and choose **Import data**. Select your settings and two CSV files, or fetch the files from an HTTPS source you choose. [File format](docs/offline-format-v1.md)
2. Choose a saved dataset and date. Inspect the available records, run clearing and download a replayable report.
3. Open **Data sources** to choose an official series, use the BIS banking dataset, or save your own HTTPS source. Use **Workspaces** to save a backup or restore one on the Mac.
4. Choose **Train liquidity models** to collect official overnight funding data. Check documented stress dates and compare single-session matching, three-session matching and the isolation forest. For each forest score, see how it changes when a funding signal stays at its earlier typical level. [Open liquidity training](https://bnelabs.github.io/beacon-rust/#training) · [Backtest design and results](docs/reviews/funding-isolation-forest.md)
5. Add the 2018–2026 Fed release history and open **Compare weekly US funding** to check four methods on the same weeks. Export a weekly report to replay the comparison offline. [Open weekly comparison](https://bnelabs.github.io/beacon-rust/#weekly-funding)

Open **Data sources → European banks’ government exposures** or **Scenarios → Portfolio overlap**. Compare the holdings reported to the European Banking Authority in June 2025, see where the data is incomplete, and recalculate the amount held above a threshold you choose. [Data and replay instructions](examples/eba-june-2025/)

Open **US output and income** from **Data sources** in the browser or **Monitoring** on Mac. Choose a quarter and cutoff to see the GDP and income estimates available at that time. [Open GDP release history](https://bnelabs.github.io/beacon-rust/#gdp-history) · [Try the May 2024 revision](docs/reviews/bea-output-and-income.md#check-a-revision-one-second-apart)

Open **Data sources → U.S. bank failures** in the browser or **Monitoring → U.S. bank failures** on Mac. Refresh the FDIC records, then choose a closing year or headquarters state. Use a receipt cutoff to reopen an earlier edition and export the selected closures. [Source and coverage review](docs/reviews/fdic-bank-failures.md)

Follow preliminary and final US repo balances in **Monitoring**. Search for **OFR** under **Data sources** in the browser. The series show overnight and open funding and funding outstanding beyond 30 days, with withheld amounts and the receipt time visible. [Repo series and review](docs/reviews/ofr-repo.md)

Open **Provider checks** within a monitored series to see which requests had finished at the selected cutoff. Successful checks show the requested dates, reported periods and response checksum. Earlier observations stay available after a later failed request. [Monitoring review](docs/reviews/monitoring.md#provider-checks-at-a-historical-cutoff)

## Get started on Apple Silicon

1. Download the app for a Mac with an Apple chip (M series) and macOS 15 or later. [Download the app](https://github.com/bnelabs/beacon-rust/releases/latest/download/BEACON-macos-arm64.zip) · [All release assets](https://github.com/bnelabs/beacon-rust/releases/latest)
2. Unzip the download and open **BEACON.app**. For checksum verification, save `SHA256SUMS.txt` and the files it lists in the same folder, then run `shasum -a 256 -c SHA256SUMS.txt`. The release notes give the signing status. Development previews may prompt you to review the app in Privacy & Security. [Apple's guidance](https://support.apple.com/en-us/102445)
3. In **Guide**, select **Open March 2023 study**. Run the baseline, then the France funding freeze. The same 90 publicly reported BIS claims settle in full in the baseline and leave USD 154.72 billion unpaid under the simulated freeze. [Source data and assumptions](examples/bis-march-2023/README.md) · [Download the study files](https://github.com/bnelabs/beacon-rust/releases/latest/download/BIS-March-2023-study.zip)
4. Open **Verification details** to inspect the cutoff, records and checksum. Select **Save report** to export a PDF, spreadsheet, JSON and CSV. The JSON can replay the calculation offline. [First-run walkthrough](docs/reviews/first-run.md)

## What works today

| Open | What you can do |
| --- | --- |
| **Clearing** | See what institutions owe, what they can pay, and who falls short. Inspect the exact data visible by your chosen date. |
| **Monitoring** | Refresh official rates, credit measures and US consumer prices. Set a refresh schedule while the workspace is open. Review cached values, threshold alerts, Federal Reserve releases and imported SEC filings offline. |
| **Liquidity stress** | Train on several signals from the US, euro area and UK. Compare unusual trading sessions, test a funding shock and inspect when Fed borrowing figures were public. |
| **Scenarios** | Compare payment priority, forced sales, funding stress, regulatory measures, estimated links and common holdings. Replay results with the original inputs and settings. |
| **Models** | Train liquidity models, check forecasts on later releases, read model cards and open sale-price calibration for forced-sale scenarios. |
| **Jobs and Workspace** | Save, cancel, retry and replay clearing or scenario jobs. Import supported BEACON 6.2.4 exports and restore portable workspace backups. |
| **Connections** | Let a model you select call BEACON's local calculations. Browse Hugging Face or connect the assistant you already use. |

The [scenario guide](docs/scenarios.md) explains what each calculation needs. The [capability review](docs/capability-parity.md) tracks original workflows that are still being migrated.

## Bring your own data

Open **Guide → Start with your own data → Save CSV starter files**. The folder contains two CSVs and a settings file (`manifest.json`). Import the sample unchanged first or edit it to declare your series, currency, institutions and who owes whom. Keep the three files together and select `manifest.json` to import.

BEACON checks the declared identity, units, dates, revisions and amounts before saving the import. It keeps publication time and local receipt separate and shows reported blanks as unavailable. [CSV format](docs/offline-format-v1.md) · [Monitoring sources and checks](docs/monitoring.md)

For a CSV download or JSON feed, open **Monitoring → Your data sources** on Mac or **Data sources → Connect a CSV or JSON feed** in the browser. Choose **Use Treasury Bills settings** to see how the preview works with official data. Use **Set up a different source** to map your own dates, values and units. Saved sources and revisions reopen offline and travel in workspace backups. [Open in the browser](https://bnelabs.github.io/beacon-rust/#custom-sources) · [Source setup and checks](docs/reviews/custom-sources.md)

To see an official feed, open **Monitoring → Overnight reverse repos** and refresh. The result shows how much cash the New York Fed accepted against Treasury securities each day. Open the verification details for the exact series, receipt time and source. [Open monitoring](https://bnelabs.github.io/beacon-rust/#monitoring) · [Source review](docs/reviews/monitoring.md#overnight-treasury-reverse-repo-operations)

Search for **ECB bank** in **Monitoring** on Mac or **Data sources** in the browser to follow quarterly liquidity coverage, core capital and problem loans. Each figure covers the aggregate for banks directly supervised by the ECB. [Browser source catalogue](https://bnelabs.github.io/beacon-rust/#sources) · [Series and verification](docs/reviews/ecb-supervision.md)

Moving files from BEACON 6.2.4? Use `beacon legacy export` to prepare a portable folder from an original snapshot, exposure manifest or job response. Then open the folder's `export.json` in **Workspace** or **Jobs**. Keep private data and its exports outside the checkout or in the ignored `local/` folder. [Migration and backups](docs/reviews/migration-release.md#prepare-an-export-from-beacon-624)

Already have a BEACON Rust workspace? Open it normally. To reclaim space used by the older imported-data layout, choose **Save backup**, then **Restore to new file**. Check the restored copy before retiring the original. Restoring a backup in an older app requires that version to recognize every saved data source. [Imported data storage and rollback](docs/reviews/migration-release.md#imported-data-storage)

Open **Monitoring → Company filings** on the Mac or **Data sources → SEC company filings** in the browser. Select a company using its SEC identifier (CIK) or import its official submissions JSON. Save listed older files under their original names. The workspace keeps filing dates, amendments and local receipts for offline review. [Open company filings](https://bnelabs.github.io/beacon-rust/#filings) · [Filing workflow and coverage](docs/reviews/monitoring.md#sec-company-filings)

## Understand a model result

Open **Models → Monthly forecast workbench** on Mac or **Forecast study → Monthly forecast workbench** in the browser. Choose a target and additional saved feeds, or run the public study with three archived US indicators. The workbench fits small decision trees in sequence, with each tree learning from errors left by the earlier ones (boosted trees). It compares the result with four simple rules on the same later months. [Method and verification](docs/reviews/monthly-workbench.md) · [Open the browser workbench](https://bnelabs.github.io/beacon-rust/#monthly-forecast)

Open **Models → Forecasts across three indicators** on Mac or **Forecast study** in the browser. Run the point-in-time research comparison on original monthly workbooks for industrial production, housing and payrolls. The results show the error, range coverage and training dates behind each check. [Official workbook links and review](docs/reviews/multisource-forecast.md) · [Open the browser study](https://bnelabs.github.io/beacon-rust/#forecast)

Open **Models → Train liquidity models** on Mac or follow **Train liquidity models** on the browser start screen. Choose the US, euro area, UK or any combination. The app fits 128 decision trees per historical window (an isolation forest) using borrowing rates, trading volume and other funding signals across three trading sessions. Open a scored date to see which earlier periods trained its trees and set its alert level. When coverage is too thin to score, the forest view shows which markets need more complete data. [Funding model review](docs/reviews/funding-isolation-forest.md) · [Sterling funding data](docs/reviews/sterling-funding.md)

If a provider is unavailable, open **Source issues** for the request and dates. Use **Retry missing data** to continue the same collection or **Train available markets** to fit from complete inputs. The exported report records the markets you requested and the ones it used.

On a scored date in **Isolation forest**, open **Test a funding shock**. Raise the borrowing premium, reduce trading volume, and compare the separate and combined scores at the same alert level. Choose the last session or all three. The map can display the combined result while the observed report keeps the published inputs. [Shock method and checks](docs/reviews/funding-shock.md)

Select **Compare with US repo balances** to fit two forests on the same dates. The second forest adds two official repo balance signals to the six signals for rates and trades. Open a market date to compare the scores and see how each signal affects the result. [Model and backtest](docs/reviews/repo-funding-model.md)

The weekly Fed borrowing research tests whether dated bank balance sheets improve next-Wednesday estimates of the discount-window balance. Its boosted trees use cash, deposits, borrowing and the Fed’s recent primary credit balances. The source tree includes a command-line replay with the forecast dates and release checks. [Study protocol and readiness review](docs/reviews/discount-window-outlook.md)

Choose **Three-session pattern** to see how activity developed over several days and compare it with a single-session score on the same dates. Export the JSON to replay it offline on the Mac or in the browser. [Daily method](docs/reviews/liquidity-stress.md) · [Three-session study](docs/reviews/funding-patterns.md)

Choose **Show closest earlier sessions** on a market card to inspect a score. Open **Fed borrowing archive** and add the March 2023 releases to compare the balance just before and at the moment the Fed published it. Import more dated Fed HTML files or export a separate archive JSON for offline work. [Fed borrowing releases](https://www.federalreserve.gov/releases/h41/)

For a longer study, use the 448-release archive and a saved US daily funding report in **Weekly US funding comparison**. The result shows four methods, their alert counts, unavailable weeks, and the dates used to fit each check. [Download the Fed archive](https://raw.githubusercontent.com/bnelabs/beacon-rust/main/fixtures/primary-credit/fed-2018-2026.json) · [Weekly comparison and results](docs/reviews/weekly-funding-protocol.md)

Open **Models → Price change from selling → Open scenario calibration** to estimate the price impact used in a forced-sale scenario. Open your trade receipts or explore the fictional example. The result shows the number of sales used to fit, the number checked later, and the average price error for three methods. [Calibration and backtest review](docs/reviews/training-and-connectivity.md)

## Connect an assistant

Use **Connections → Connect a command-line assistant (MCP)** to copy setup for Codex, Claude Code, Antigravity CLI or OpenCode. Sign in within that client using the account or plan you already use. Ask it to run the March 2023 baseline and France funding freeze. The tool receipt shows the calculation and its checksum. You can also grant the local assistant access to read monitoring or to refresh feeds and change rules.

Connected assistants can run seven scenario calculations and verify saved results. Use **Save inputs** to move a case between the Mac app and browser with its settings. The tools return the same calculation summary and checksums on both platforms. [Scenario tools and file formats](docs/model-tools.md#run-and-verify-scenarios-with-an-assistant)

From the browser, **Connections → Use Codex on this Mac** lets you run a task through the same Mac's signed-in Codex command-line app. Start the companion from the unzipped app and enter the address and connection code it displays. The browser shows the BEACON tool results alongside the answer. [Browser companion setup](docs/model-tools.md#use-a-signed-in-cli-from-the-browser)

For a direct API connection, choose a provider and enter your own key. Under **Models → Browse Hugging Face models**, you can filter the public list and open a model card before supplying a token. You can also point BEACON at a tool-capable OpenAI-compatible server running on your Mac. Start with sample data. An external provider receives the task and the calculation summaries you choose to share. [Setup, data scope and client checks](docs/model-tools.md)

## Command line

```sh
beacon="$PWD/BEACON.app/Contents/MacOS/beacon"
"$beacon" --version
"$beacon" study --output ./baseline
"$beacon" study --funding-freeze --output ./funding-freeze
"$beacon" replay ./funding-freeze/result.json
"$beacon" liquidity fit --through 2024-12-31 --output funding-report.json
"$beacon" liquidity replay funding-report.json
"$beacon" scenario fit-price-impact > price-fit.json
"$beacon" scenario replay-price-fit price-fit.json
"$beacon" assistant models --provider hugging-face --details
```

Use `--help` to find the remaining commands. Without `--db`, the desktop and CLI share `~/Library/Application Support/BEACON/beacon.redb`. Use a new folder for each report export.

## About this migration

The desktop and command line use the same Rust models. Python supports the test comparison with BEACON 6.2.4. GitHub's Apple Silicon runners build the app, test it and measure key calculations. [Migration plan](docs/rust-migration-plan.md) · [Hosted checks](https://github.com/bnelabs/beacon-rust/actions/workflows/macos.yml) · [Apple Silicon distribution](docs/macos-distribution.md) · [Pinned original source](https://github.com/bnelabs/beacon/tree/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8)
