# BEACON Rust in a browser

Open **Data sources → SEC company filings** to import a company's EDGAR submissions JSON. Open a listed older file after the main company file, and keep the older file's original name. **Saved filings** can show what the workspace had received by any UTC cutoff. The JPMorgan excerpt provides three published filings to try, with links to their original indexes. [SEC file guide](https://www.sec.gov/search-filings/edgar-application-programming-interfaces) · [Excerpt sources](../fixtures/filings/README.md)

The browser preview is maintained on `codex/browser-wasm`. GitHub Actions builds the app for GitHub Pages, runs the shared Rust tests, and checks the browser workflow at the same path used by Pages. The first visit downloads the app. Once Workspaces shows that the browser has saved it, reload and use it offline. Compatible browsers can also add it to the home screen. When a new version is ready, finish any work in the current tab and select **Reload to update**.

The study, import and vintage checks, clearing, scenarios, model fits, and backup checks use `beacon-core`. A browser worker keeps calculations away from the page controls. Opening the app only loads its own files. Official-source refreshes and assistant calls use the connection you select. Data selected for import stays on the device in browser storage (IndexedDB). The offline app cache contains only the published application files. A portable backup lets you move data to the Mac app and keep it if you clear site data.

## Browser parity review

| Capability | Browser preview | Evidence needed for parity |
| --- | --- | --- |
| March 2023 study, CSV import, receipt cutoffs, clearing and replay | Import the original bytes from local files or a compatible HTTPS source. Inspect observations, revisions, receipts, who owes whom and starting cash at a cutoff. Run and replay the shared Rust calculation. | Check exact input and result digests across browser and Mac, including later revisions and imported workspaces. |
| Priority, forced sales, funding, regulatory ratios, estimated links, and price fitting | Run the shared Rust methods with an input file or editable JSON settings, read result tables and replay exports. Estimated links have a map, and price fitting reports fitting and later errors and the check for use in forced sales. | Compare nondefault inputs and portable reports across platforms on larger workspaces. |
| Workspace backup | Verify and open portable archives in a separate browser workspace. Save an archive from the browser. | Exercise native-to-browser and browser-to-native transfer, larger workspaces and failure recovery. |
| Official refresh, news, and alerts | The New York Fed overnight reverse repo series, FDIC domestic deposits, World Bank bank credit and CFTC Treasury futures positioning refresh directly. Both Bank of England series, IMF household debt and Federal Reserve releases use verified copies on Pages. Monitoring has cutoffs, active-app schedules, saved threshold alerts and portable backups. | Verify refresh and recovery under browser suspension. |
| Liquidity stress | Collect funding data for the US, euro area and UK. Train isolation forests in WebAssembly and replay daily results offline. Check the combined effect of higher borrowing costs and lower volume. The US view can also compare two forests using official rates, trading volumes and balances outstanding. | Original preliminary receipts and independent later event labels are needed for an advance-warning test. |
| Reports, maps, legacy import and saved jobs | Clearing exports use the Mac PDF and spreadsheet templates plus JSON and CSV. Exposure maps use the same cutoff and location scope. Workspaces open original or portable 6.2.4 exports. Clearing and scenario jobs keep the original inputs, can be canceled or retried, and replay saved results. | Verify transfers and interrupted job recovery in actual mobile browsers. |
| Inference, Hugging Face and local assistants | The Connections view supports Hugging Face, OpenAI, Gemini, and a compatible HTTPS provider. The model runs BEACON WebAssembly tools and returns separate calculation receipts. Compatible browsers can also offer the public study, model cards and calculations with supplied inputs through WebMCP. | Exercise tool-capable models with authorized credentials. Local signed-in clients need a user-authorized connection to the native tools. A public page cannot start a desktop CLI or read macOS Keychain. |

Unkernel demonstrates a browser worker with a separate storage interface. BEACON follows that separation and compiles its own Rust engine directly to WebAssembly. It uses the browser’s own storage and keeps payment calculations runnable without a network relay. [Unkernel worker design](https://github.com/pithings/unkernel/blob/3ef745b6d1bbe3c0af1f96cb0ed5591bf7ea2d56/README.md) · [Web Worker reference](https://developer.mozilla.org/en-US/docs/Web/API/Web_Workers_API/Using_web_workers) · [Native messaging](https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/Native_messaging)

The worker interface accepts named operations with JSON inputs and produces a result or validation error. For a new operation, use the existing Rust routine and add the same success, error, and replay examples to the desktop and browser checks before claiming parity. GitHub Pages hosts only the application files.

WebMCP is an experimental browser interface. The registered tools can run the public study, read the model cards, or run any of the seven scenario and fitting methods on supplied inputs. A saved-result tool repeats the calculation and returns its checksum. These tools receive the inputs supplied in the call. Hosted tests check registration and execution using a compatible test interface. [Chrome's WebMCP guide](https://developer.chrome.com/docs/ai/webmcp) · [Scenario tool review](https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/scenario-depth.md#scenario-tools-and-saved-inputs)

The Hugging Face catalogue uses the public model list and filters for live providers that support tools. A selected API token stays in the open tab. A scoped task can share dataset identifiers, receipt counts, or calculation summaries from the current workspace with the selected provider. The browser checks this scope for each tool call. A task can also use a selected scenario file. The model receives the calculation summary while the original file stays in the browser. Hosted checks use a simulated provider and verify that the returned study checksum belongs to the WebAssembly calculation. [Hugging Face model catalogue](https://huggingface.co/docs/inference-providers/hub-api) · [Tool calling guide](https://huggingface.co/docs/inference-providers/guides/function-calling)

## Screen review

The desktop review checked the compact navigation, paper and ink colors, the two payment totals, the source panel and the results table. The browser uses the existing BEACON logo, real calculated rows and export buttons. On a narrow screen the navigation moves above the workspace, the source panel follows the result, and the amounts share a unit caption to keep all payment columns visible. Hosted checks capture both sizes after both cases run.

The mobile checks use WebKit with the iPhone 15 profile and Chromium with the Pixel 7 profile. Each imports CSVs, runs clearing, and reopens the saved dataset offline. These checks use test browsers on hosted runners. Actual iOS and Android hardware remain separate checks.

## Provider access check

On 30 November 2026, bounded requests from the Pages origin returned browser access headers for the ECB short-term rate, BIS credit ratio and New York Fed SOFR. The Bank of England Bank Rate CSV and Federal Reserve Board press feed returned successfully without an access header. The Bureau of Labor Statistics' single-series GET returned the exact CPI series for three calendar-year blocks and allowed browser access. The browser uses that route and the same validation rules. [ECB series](https://data.ecb.europa.eu/data/datasets/EST/EST.B.EU000A2X2A25.WT) · [BIS API](https://stats.bis.org/api-doc/v2/) · [New York Fed API](https://markets.newyorkfed.org/static/docs/markets-api.html) · [BLS API](https://www.bls.gov/developers/api_signature.htm)

Hosted builds check the two UK series, the IMF household debt series and the Federal Reserve's monetary policy feed before publishing public copies. They retain the upstream retrieval time, and the browser records its own receipt when it checks the copy. If an official request fails, the build can reuse the former copy with its original date and checksum. [Bank of England reuse terms](https://www.bankofengland.co.uk/legal/) · [SONIA publication](https://www.bankofengland.co.uk/markets/sonia-benchmark/sonia-key-features-and-policies) · [Federal Reserve RSS](https://www.federalreserve.gov/feeds/feeds.htm)

In **Monitoring**, choose **Overnight reverse repos** and select **Refresh from source**. BEACON checks completed operations, totals the accepted Treasury amounts in billions of US dollars, and records when the browser received the data. Earlier FRED records are available under **FRED reverse repos (saved history)**. The new contract uses a distinct series identity. [New York Fed operations](https://www.newyorkfed.org/markets/desk-operations/reverse-repo) · [Terms](https://www.newyorkfed.org/privacy/termsofuse) · [FRED API terms](https://fred.stlouisfed.org/legal/)

Open **Provider checks** on a monitored series to inspect requests that finished by the selected cutoff. Successful receipts give the requested dates, the response checksum, and the number of reported, missing and revised periods. A failed check leaves the previous certified observations available. The history travels in the workspace backup. [Monitoring evidence](https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/monitoring.md#provider-checks-at-a-historical-cutoff)

## Liquidity stress

Select **Compare with US repo balances** to train two forests on the same earlier sessions and check both on the same later dates. The second forest learns eight funding signals, including changes in two balances published by the Office of Financial Research. The March 2023 result is one of the historical checks. The forest with balances missed that stress window in the verified run. [Method, results and limits](https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/repo-funding-model.md)

Choose **Train liquidity models** on the start screen. Select the US, euro area, UK or any combination and a date range. The default range starts in April 2018 and goes through yesterday. The euro-area series starts in October 2019. Fetches are split by calendar year. Secured US funding uses six-month batches to stay below the provider’s row limit. BEACON checks the requested dates, exact series and units, rejects duplicate observations and keeps the checksum and receipt time for each response. [New York Fed reference rates](https://www.newyorkfed.org/markets/reference-rates/additional-information-about-reference-rates) · [ECB euro short-term rate](https://data.ecb.europa.eu/data/datasets/EST) · [ECB deposit facility rate](https://data.ecb.europa.eu/data/datasets/FM/FM.D.U2.EUR.4F.KR.DFR.LEV) · [Bank of England sterling funding](https://www.bankofengland.co.uk/statistics/details/further-details-about-wholesale-interbank-sterling-market-data/)

The map opens on the isolation forest. It gives the number of signals, earlier fits, trees per fit and later sessions scored. If a selected market lacks enough history, the forest view shows that coverage gap. Select a trading day or a documented episode. Switch **Map view** to **Three-session matching** or **Single session** to see the other methods. Open **Data coverage, fitting dates and checksums** for unavailable dates, the fitting and alert-setting periods, and the later dates the model actually scored. Export the JSON to replay the results offline on Mac or in the browser. [Isolation forest study](https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/funding-isolation-forest.md) · [Three-session study](https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/funding-patterns.md)

The model compares six US funding signals and five euro-area signals against earlier trading sessions. Typical values and variation come from 252 earlier complete sessions. A separate 60-session window sets the alert level. This level stays fixed through the month being checked. The checks use historical values retrieved now. Historical corrections can differ from the first release. The report covers wholesale funding conditions and the locations represent markets. It includes documented stress episodes and a comparison period outside those episodes. [September 2019 repo review](https://www.federalreserve.gov/econres/notes/feds-notes/what-happened-in-money-markets-in-september-2019-20200227.html) · [March 2020 market review](https://www.federalreserve.gov/publications/2020-november-financial-stability-report-borrowing.htm) · [March 2023 banking stress review](https://www.ecb.europa.eu/press/financial-stability-publications/fsr/html/ecb.fsr202305~65f8cb74d7.en.html)


When a source is unavailable, open **Source issues** for the failed request dates. Use **Retry missing data** to continue the same collection, or **Train available markets** to use complete inputs already checked in this tab. The report records the requested and used markets. Browser assistants can opt into the same behavior with `use_available_markets`.

## Fed borrowing archive

Open **Data sources → Fed borrowing archive**, then **Add March 2023 releases**. Choose the buttons around the March 16 release to check when the higher amount first became public. Use the receipt clock to see when the archive recorded the data. Add more dates by saving individual pages from the Fed calendar as HTML and choosing those files in BEACON. Export the archive to open it in the Mac app or with `beacon fed-borrowing inspect`. [Fed release calendar](https://www.federalreserve.gov/releases/h41/)

In **Liquidity stress**, **Single session → Show closest earlier sessions** lists the eight historical dates behind a score. In **Isolation forest → Signals behind this score**, see how the result changes when a funding signal stays at its earlier typical level.

On a scored date, open **Test a funding shock**. Set the increase in the borrowing premium and the reduction in trading volume. Compare each change alone and both together at the same alert level. Export the check and use the map to compare it with the observed score. A browser assistant with access to the open funding report can run the same calculation through `beacon_test_funding_shock`. [Method and official-data results](https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/funding-shock.md) · [Desktop and phone checks](https://github.com/bnelabs/beacon-rust/actions/runs/46642117007)

## U.S. bank failures

Open **Data sources → U.S. bank failures** and refresh both FDIC sources, or import their original files. Choose a year and headquarters state to inspect the recorded closures and export them as CSV or JSON. The saved edition opens offline and keeps its original receipt time. [Coverage and reconciliation rules](https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/fdic-bank-failures.md)

## US repo balances

Search for **OFR** in **Data sources**. Open one of the four official series and choose **Refresh from source**. The balances cover centrally cleared overnight and open repo and repo longer than 30 days. Preliminary and final amounts have their own series and receipts. Open the verification details for the receipt, or choose an earlier cutoff in the saved workspace. [Source review](https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/ofr-repo.md)

## Weekly US funding comparison

Collect a US daily funding report and add the 2018–2026 releases under **Fed borrowing archive**. Open **Compare weekly US funding** and run all four methods on the same weeks. You can also choose either input from a JSON file. Select a scored Wednesday to see the US map, each method's alert and when the borrowing balance became public. Export the result for replay in the browser, Mac app or command line. [Methods and evaluation dates](https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/weekly-funding-protocol.md)

## US output and income

Open **Data sources → GDP release history** and refresh the official workbook copy or import the original XLSX. Select a quarter and UTC cutoff to see each estimate available at that time. Leave the quarter blank for the latest known estimate per quarter. The receipt clock uses when this workspace first obtained each release. CSV and JSON exports include the source checksum and release and receipt times. The archive travels in a workspace backup. [BEA workbook and methods](https://www.bea.gov/data/gdp/gross-domestic-product)

## Archived monthly results

Open **Workspaces → Verify a saved result** to replay a monthly research report. The data catalogue links to the original Philadelphia Fed workbook. [Research methods and evidence](https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/forecast-evidence.md)

## Remote tool servers

Open **Connections → Connect to a tool server (MCP)**. Enter the server's exact HTTPS endpoint and its access token if needed. Select **Connect and list tools**, choose one, and enter its inputs. The response can be reviewed or saved as JSON. The site keeps the token in the current tab and sends it only to the selected endpoint.

The server must allow the Pages origin in its browser access settings (CORS). The connector uses the July 2026 Streamable HTTP protocol, with a fallback to the supported 2025 handshake revisions. It accepts JSON replies and request-scoped event streams. For a 2025 server that creates sessions, expose `Mcp-Session-Id` in the response and permit it on subsequent requests. For the current protocol, permit `MCP-Protocol-Version`, `Mcp-Method`, `Mcp-Name` and the `Mcp-Param-*` headers required by your tools. Both routes use a supplied bearer token or a public endpoint. [Current MCP transport](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http) · [2025 transport](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports)

The **AI provider** form supports the Claude Messages API in addition to OpenAI, Gemini, Hugging Face and compatible servers. Browser-hosted API tasks use provider keys. To use Claude Code, Antigravity CLI or OpenCode with their existing sign-ins, start them directly on the Mac and connect BEACON's local calculation tools. [Claude Messages](https://platform.claude.com/docs/en/api/messages) · [Local assistant setup](https://github.com/bnelabs/beacon-rust/blob/main/docs/model-tools.md#connect-a-command-line-assistant)

A tool can return a compatible dataset in `structuredContent.beacon_dataset` with schema version 1 and three UTF-8 fields named `manifest_json`, `observations_csv` and `exposures_csv`. Review the response and select **Check and save dataset**. The same Rust importer applies identity, unit, receipt and exposure checks before adding the data to the active workspace.

## Use Codex on the Mac

From **Connections → Use Codex on this Mac**, pair a signed-in Codex CLI with the browser on the same computer. The BEACON 0.5.0 app includes the companion command. The browser sends only the task you submit and displays the returned answer and calculation details. Use a recent Chrome and allow local access when prompted. Disconnect clears the code and result from the page. Stopping the companion in Terminal ends the local connection. An iPhone or Android browser can still use HTTPS connectors. [Companion setup and scope](https://github.com/bnelabs/beacon-rust/blob/main/docs/model-tools.md#use-a-signed-in-cli-from-the-browser)

## Find or add data

**Data sources** lists the official series by provider, period and unit. Open a series to refresh it or view saved records. **Use BIS dataset** opens the checked bank-claim data in the regular workspace, where you can inspect it, make a cash assumption, run clearing or save a job. The Federal Reserve releases and Philadelphia Fed workbook entries lead to the workflows that use them.

Under **Your own sources**, save the three public HTTPS file addresses for a BEACON dataset. Fetch them again when the provider posts an update. The browser checks each new version with the same Rust rules. These saved addresses belong to the browser's workspace. Files and certified results travel in the portable backup. One-time addresses with query parameters can also be entered on **Import data**.

### ECB bank supervision

Search **ECB bank** under **Data sources**. Open liquidity coverage, core capital or problem loans, then choose **Refresh from source**. The figures cover the aggregate of significant banks under direct ECB supervision, with a reporting group that can change over time. The app keeps the quarter end, the full source identity and the time the browser received the data. Each saved series can be opened offline. [ECB release and data checks](https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/ecb-supervision.md)

## Compare European bank holdings

Open **Data sources → European banks’ government exposures → Open portfolio analysis**, then select **Run scenario**. The June 2025 disclosure uses European Banking Authority data. The result lists coverage and exclusions, compares institution pairs and calculates the holdings above a threshold you choose. Select **Save pairs CSV** for every pair or **Save result** to replay the complete report from **Workspaces**. Choose **Save inputs** to open the case on Mac or in the browser. In the browser, choose **Queue saved inputs** to run it from Jobs and keep the calculation in a portable backup. The built-in study runs offline once the browser has saved the app. [Scope and source checks](https://github.com/bnelabs/beacon-rust/tree/main/examples/eba-june-2025)

## UK overnight funding

Open **Data sources → UK overnight funding → Open UK funding**. Select the dates and build the map. The app fits five sterling signals using the official Bank of England copy. The archive covers reformed SONIA from April 2018. It keeps the time the source copy was collected and when the browser received it. After first collection, the same browser can fit another date range from its cached copy offline. Connected browser agents can use `beacon_fit_funding`. The built-in assistant offers the same calculation. [Data contract, comparison and limits](https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/sterling-funding.md)

## Check forecasts against archived releases

Open **Forecast study**, download the three official monthly workbooks from the links, and select them in the form. The shared Rust engine compares five methods for one- and three-month growth. You can inspect the earlier months that informed a forecast, the matching later dates, and how often the published outcome landed inside the range. **Save report JSON** preserves everything needed for offline replay in the browser or on Mac. **Save input JSON** supplies the connected browser tool `beacon_fit_forecast_study` with the exact input. The public site links to the original workbooks. [Protocol and results](https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/multisource-forecast.md)

## Fit a monthly forecast from saved sources

Open **Forecast study → Monthly forecast workbench** and choose **Fit from saved sources**. Choose one target, up to seven additional feeds, and the months for fitting and evaluation. Each month uses the readings that were available then. The result lists the source coverage, dates omitted, error and forecast range for boosted trees and four simple rules. The same screen also fits the original payroll, industrial production and housing release workbooks. Save a report to replay it offline or use the prepared inputs with `beacon_fit_monthly_forecast`. [Live workbench](https://bnelabs.github.io/beacon-rust/#monthly-forecast) · [Research results and source requirements](https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/monthly-workbench.md)

## Connect a CSV or JSON feed

Open **Data sources → Connect a CSV or JSON feed**. Try the official monthly **Treasury Bills settings**, or enter the address, dates, values and units for your own series. Check the preview before saving. Refresh to retain later revisions, or export the selected cutoff as CSV or JSON. Saved history travels in a workspace backup. Use a downloaded response when a provider limits requests from websites. [Setup and verified results](https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/custom-sources.md)
