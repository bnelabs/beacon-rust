# BEACON Rust milestone reviews

The [migration plan](rust-migration-plan.md) defines the acceptance criteria. The [capability parity review](capability-parity.md) tracks the original workflows and desktop usability checks. Each review records the tested revision, expected and observed results, gaps, and the decision on readiness to advance.

| Milestone | Status | Evidence required to advance |
| --- | --- | --- |
| 1. Offline slice | Accepted 30 November 2026 | Fresh Apple Silicon bundle, CSV import and certification, repeat import, late revision, clearing parity and JSON replay |
| 2. Monitoring | Initial slice accepted. Provider check history verified on Mac and in the browser. | Pinned provider contracts, per-series freshness, recorded fixtures, bounded live checks and offline restart. Direct SEC access remains open. [Provider history](reviews/monitoring.md#provider-checks-at-a-historical-cutoff) · [Source coverage](reviews/source-catalogue.md) |
| 3. Scenario depth | Core workflows accepted. Scenario tools and portable inputs verified on Mac and in WebAssembly. | Layered clearing, fire-sale, funding, ratios, network estimation, orientation, convergence and replay. [Scenario tools](reviews/scenario-depth.md#scenario-tools-and-saved-inputs) · [European bank holdings review](reviews/portfolio-overlap.md) |
| 4. Migration and release | Mac preview verified. Distribution workflow staged. | The 0.29.0 archive replayed previous browser reports and preserved the requested coverage of a partial training run. The public ZIP matched its tested archive and opened in a fresh macOS account. Apple notarization still needs organization credentials. [Latest preview](reviews/migration-release.md#0290-preview) · [Upgrade and measurements](reviews/migration-release.md#imported-data-storage) · [Distribution review](reviews/migration-release.md#developer-id-distribution) |
| Forecast evidence | Archived indicator and funding studies verified for research | The US forest with two additional repo balance signals missed the March 2023 comparison. The forward grader verified the first Fed borrowing forecast and is awaiting the outcome. [Forecast review](reviews/forecast-evidence.md) · [Repo balance model](reviews/repo-funding-model.md) · [Forward receipt and grader](reviews/discount-window-outlook.md) |
| Assistant connections and model fitting | Sample path verified | Both local connection protocols, Hugging Face public catalogue and four client setup formats. The [connection review](model-tools.md#connection-reviews) records the scope of each client check. |
| Model inventory and Apple Silicon compute | Local fit verified | Model cards record the current price fit and original forecast models. The [training and connectivity review](reviews/training-and-connectivity.md) covers backtests, data quality and local models. The [compute review](reviews/apple-silicon-compute.md) records CPU timings and what would qualify a faster training or prediction path. |
| First-run desktop workflows | Sample and import checked on M1 | The Guide, report save, exact replay and next actions across the app are covered by the [first-run review](reviews/first-run.md). |
| Official releases and indicators | Live and offline flows checked on M1 | Federal Reserve headlines, Bank of England policy and overnight rates, and US consumer prices. [News review](reviews/news-and-releases.md) · [Numerical feeds](reviews/monitoring.md#uk-rates-and-us-prices) |

## Milestone 1

The hand-checkable example expects payments of USD 5, 0 and 6 for A, B and C before the revised network is available. The total shortfall is USD 14, with a zero residual. After the revision becomes visible, the shortfall is USD 4. Repeat import must preserve the original receipt and certificate. The native workflow must inspect both vintages and export a result that replays from its JSON alone.

Reviewed revision `2a2ed02` on 30 November 2026. **Accepted.** Monitoring can advance.

- The GitHub-hosted arm64 job passed formatting, Clippy, eight Rust tests, bundle signing verification, and the fresh-bundle smoke test. The smoke test confirmed persistence across processes, repeat import, cutoff behavior, JSON/CSV exports, replay, and numerical parity with the pinned BEACON 6.2.4 kernel. [Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46385310368)
- The native test opened the checksum-verified bundle on an M1 Air with an empty store. The import added three observation revisions and two network editions. A repeat added zero. A cutoff before local receipt showed no records. The synthetic example then displayed revisions 1 and 2 with shortfalls of USD 14 and USD 4, respectively, and converged in three iterations with zero residual. Keyboard focus moved to the import control, and the native file panels imported and exported successfully.
- The native JSON export replayed exactly with network access denied. The CSV listed the three institutions and carried the same input digest as the JSON certificate.
- The hosted single-layer benchmark used 200 institutions and 199 liabilities across 31 solver runs. Median runtime was 135.792 µs and maximum runtime was 494.167 µs. The multi-layer target is reviewed in Milestone 3.
- The reviewed artifact is an ad hoc signed development bundle. Cold-start and settled idle memory measurements remain open for release verification.

The [offline process review](reviews/offline.md) traces the original import, vintage, clearing and export paths and records the changes made for native delivery.

## Milestone 2

Reviewed revision `ea8d93a` on 30 November 2026. **The initial monitoring slice is accepted.** The complete adapter and alert coverage stays in the parity ledger. Scenario-depth work can begin.

The hosted arm64 run passed 13 Rust tests, the fresh-bundle verification, the pinned clearing comparison, and a check for the app icon resource. The regenerated archive was signed and passed its checksum. [Branded Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46391941673)

On the M1 Air, the review verified a visible primary refresh action and four readable value or status summaries in the normal window. The expert details retain full numbers, the exact cutoff, the certificate, and links to the source and terms. The BEACON mark rendered in the native header, and the signed bundle contains the macOS icon. The review instance was closed and its temporary bundle and store were removed.

The first four contracts passed fixture and persistence tests. Native probes verified the ECB rate and two separate BIS histories. The authenticated FRED path was unverified during this review. The [monitoring process review](reviews/monitoring.md) records the reference behavior, what changed, and the desktop usability findings.

Builds and benchmarks run on hosted CI. Native review uses an isolated local directory. Close review instances and remove temporary bundles and check output when each review ends.

The 0.6.0 release added two more certified feeds. The Apple Silicon run passed the full Rust suite, original parity checks and bundle verification. On the M1 Air, a fresh bundle fetched FDIC domestic deposits and World Bank bank credit. Reopening with networking denied reproduced the same FDIC observations and a cutoff before collection hid both the observations and the later provider check. [Hosted evidence](https://github.com/bnelabs/beacon-rust/actions/runs/46492005213) · [Release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.6.0)

The 0.8.0 development release added CFTC Treasury futures positions and IMF US household debt. Both fixed series passed in the browser and the fresh Mac bundle on the M1 Air. Offline restart preserved both histories and a cutoff before collection hid them. [Source review](reviews/monitoring.md#cftc-treasury-futures-and-imf-household-debt) · [Browser evidence](https://github.com/bnelabs/beacon-rust/actions/runs/46506904821) · [Apple Silicon evidence](https://github.com/bnelabs/beacon-rust/actions/runs/46517091068)

The 0.9.0 company filing workflow passed for imported SEC files, including older documents and amendments. Mac and browser preserved the company, period and receipt through an offline reopen. The released Mac app restored a browser backup without changing the earlier cutoff. Direct EDGAR requests received HTTP 403 from the review Mac and the hosted runner. Live SEC access remains open. [Filing review](reviews/monitoring.md#sec-company-filings) · [Apple Silicon release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.9.0)

The 0.10.0 Fed primary credit archive passed checks on seven original weekly releases. The browser and M1 Air restored the published values and separate receipt times offline. The Mac also collected the selected releases directly. [Archive review](reviews/liquidity-stress.md#follow-up-for-bank-funding-stress) · [Browser deployment](https://github.com/bnelabs/beacon-rust/actions/runs/46533873451) · [Apple Silicon release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.10.0)

The 0.11.0 archive verified 448 consecutive weekly releases. All Wednesday balances matched the current FRED copy of the series, which was checked separately from the Board's publication clock. The native range collector preserved the original link and printed date for a Thanksgiving release and reused the saved row on repeat collection. [Archive and comparison review](reviews/weekly-funding-protocol.md#executed-comparison)

The 0.13 series moved overnight Treasury reverse repo collection to the New York Fed after reviewing FRED's API storage terms. The direct feed passed exact amount checks, a repeat refresh, earlier cutoffs and offline reopen on the M1 Air. The browser also passed the live check and offline reopen in an iPhone profile, and the same backup reopened on Mac. **The direct source is accepted for this workflow.** The older FRED connector is saved history, and direct SEC access still needs a supported live check. [Terms and data review](reviews/monitoring.md#overnight-treasury-reverse-repo-operations) · [Browser deployment](https://github.com/bnelabs/beacon-rust/actions/runs/46550128548)

The public 0.13.1 Apple Silicon download matched the tested archive byte for byte. A fresh macOS runner account opened it, created the empty workspace and closed the app before the offline clearing check. Its SHA-256 is `7d359789ab7750b780a4458655d1169b38c7c7abb11acd1ca72cb22f183bf247`. [Apple Silicon download](https://github.com/bnelabs/beacon-rust/releases/tag/v0.13.1) · [Clean-account check](https://github.com/bnelabs/beacon-rust/actions/runs/46551140760)

The 0.28.0 preview reopened 28 certified SOFR observations from a 0.27.0 workspace and preserved the earlier successful checks through a later outage. Mac and WebAssembly returned the same values, certificates and provider outcomes at three exact cutoffs after a backup moved both ways offline. [Provider history review](reviews/monitoring.md#provider-checks-at-a-historical-cutoff)

The 0.29.0 funding collection preserves completed checks during provider failures and retries only outstanding requests. Users can explicitly fit from complete markets. The result identifies the original and fitted coverage, and Mac and browser replayed each other's exported partial reports offline. [Funding recovery review](reviews/liquidity-stress.md#recover-a-collection)

## Milestone 3

Layered clearing, coupled fire sales, funding, balance sheet stress, and network estimation passed pinned numerical comparison and native export replay. Certified and estimated maps were checked on the M1 Air. The [scenario depth process review](reviews/scenario-depth.md) records acceptance of the core scenario milestone and tracks the remaining original workflows.

## Milestone 4

Portable backup and restore, historical CSV and Parquet data, bilateral exposures and archived jobs passed the hosted checks. In 0.3.0, the new export command prepared those legacy inputs from original-shaped files. On the M1 Air, their historical answers and an exact job attachment survived backup and restore with networking denied. The development bundle met the startup and idle memory targets on the M1 Air. Hosted startup exceeded the target in this run. [Migration and release process review](reviews/migration-release.md)

### Development release 0.4.0

The hosted arm64 build at `2f9224c` passed the full suite, fresh-bundle checks, benchmarks and reference comparisons. On the M1 Air, a new copy of the signed bundle ran both cases of the March 2023 banking study and replayed the funding freeze offline. The baseline paid all USD 1.54 trillion due. Under the funding freeze, eight of ten systems fell short and left USD 154.72 billion unpaid. The browser and native input and result checksums matched exactly. The same Mac bundle recorded a live SOFR alert and preserved its receipt and next check time through an offline backup and restore. **Ready for a development release.** Developer ID signing and notarization remain open. [Arm64 evidence](https://github.com/bnelabs/beacon-rust/actions/runs/46462436853) · [Study method and data](../examples/bis-march-2023/README.md)

### Clean-account launch of the 0.11.0 preview

A separate arm64 runner downloaded 0.11.0 without authentication, verified its SHA-256 and signature, and opened it through macOS Launch Services. Its account had no BEACON directory before launch. The app created an empty default workspace. The check closed the window and reproduced the three-institution clearing result with networking denied. **The development preview passed the clean-account check.** Distribution signing, notarization and first launch with the browser's quarantine label remain open. [Clean-account run](https://github.com/bnelabs/beacon-rust/actions/runs/46540032994) · [Public download](https://github.com/bnelabs/beacon-rust/releases/tag/v0.11.0)

### Hosted distribution path

The 0.22.0 public preview matched all three files in its verified build. The new verification job downloaded the same app without authentication, matched its checksum, opened it in a fresh runner account and replayed clearing offline. The distribution check refused the preview because its signature is ad hoc. The signing run stopped at the missing organization credentials and published no artifacts. **Development preview remains the release decision.** [Public verification](https://github.com/bnelabs/beacon-rust/actions/runs/46601057434) · [Distribution review](reviews/migration-release.md#developer-id-distribution)

## Browser release and portable workspaces

The public site opens the data workspace. The calculation engine uses the shared Rust crate compiled to WebAssembly. Hosted Chromium, iPhone WebKit and Android Chromium profiles imported a real dataset, cleared it, ran a saved job and restarted offline. The desktop browser also imported a selected HTTPS dataset and inspected individual observations and claims. The browser's model-provider test ran a user-selected sale history locally and returned its summary and checksum. The signed-in Mac assistant clients and complete original forecast and research workflows have separate parity checks. [Live app](https://bnelabs.github.io/beacon-rust/) · [Browser review](https://github.com/bnelabs/beacon-rust/blob/codex/browser-wasm/web/README.md) · [Import evidence](https://github.com/bnelabs/beacon-rust/actions/runs/46471436705) · [Assistant and mobile checks](https://github.com/bnelabs/beacon-rust/actions/runs/46472399659)

The 0.4.1 Apple Silicon build opened a live browser backup on an M1 Air with networking denied. It preserved the certified BIS dataset, two rate histories, and the Federal Reserve release archive. The 30 SONIA observations kept their upstream retrieval time. The re-exported workspace contained the same state as the browser backup. The public browser app also restored the Mac's export and produced an identical workspace on re-export. **Browser and Mac backup compatibility passed in both directions.** [Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46471508143) · [Release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.4.1)

**Data sources** lets users select an official series, open the BIS claims as a working dataset, find the Philadelphia Fed workbook, or save addresses for their own certified data. The hosted browser check selected an official series and fetched a saved source after reopening the workspace. [Live catalogue](https://bnelabs.github.io/beacon-rust/#sources) · [Hosted source checks](https://github.com/bnelabs/beacon-rust/actions/runs/46477834917)

The custom CSV and JSON source workflow passed a live Treasury data check and two-way offline backup restoration between Mac and WebAssembly. The Android test preserved a late revision, refused an unexpected unit and reproduced the earlier view after restore. [Custom source evidence](reviews/custom-sources.md#release-checks)

**Connections** pairs the browser with a Codex CLI on the same Mac. The packaged companion test used a test CLI and the real BEACON clearing engine. The installed Codex also called the actual model tool offline and returned the same result checksum. A live subscription request remains open. [Connections review](model-tools.md#connection-reviews)

**Liquidity stress** trains on daily overnight funding rates and trading activity in the US, euro area and UK. It shows later scores, source coverage, comparisons and observed drivers on a map. The shock check shows the effect of higher borrowing costs and lower volume separately and together. The September 2019 check found that two changes that stayed below the alert level individually could pass it together. [Liquidity stress review](reviews/liquidity-stress.md) · [Combined funding shock evidence](reviews/funding-shock.md) · [Forecast review](reviews/forecast-evidence.md)

**Forecast study** uses three archives of the releases available each month. Its historical results and saved study export match across the Mac app and public WebAssembly engine. The 0.18.0 public zip passed its checksum and opened in a fresh Apple Silicon account. [Forecast study and verification](reviews/multisource-forecast.md) · [Apple Silicon download](https://github.com/bnelabs/beacon-rust/releases/tag/v0.18.0)

**Monthly forecast workbench** can fit from selected sources already saved in the user's workspace. The 0.20.0 Mac app and browser report the same backtest, source coverage and dates that could be scored. Assistant tools can run the same calculation with explicitly selected inputs. [Method and checks](reviews/monthly-workbench.md) · [Apple Silicon release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.20.0)

The 0.10.0 funding review reproduced all 2,364 later market sessions and verified how the model produced the September 2019 alert. Changing trade volume alone changed the computed score. The dated Fed archive supplies timing evidence for the March 2023 episode, where the daily detector missed the US stress. **The score explanation and archive passed research use.** A combined early-warning model still needs a separately dated evaluation. [Official-data review](https://github.com/bnelabs/beacon-rust/actions/runs/46532963211) · [Release and scoring checks](reviews/liquidity-stress.md)
