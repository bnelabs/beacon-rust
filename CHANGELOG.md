# Changelog

BEACON Rust uses [Semantic Versioning](https://semver.org/). During the work-in-progress 0.x series, minor releases mark new capabilities or compatibility changes. Patch releases fix problems within a minor release. The CLI, local assistant server and macOS app draw their version from the Cargo workspace. The separate macOS build number identifies a packaged build.

## [Unreleased]

### Changed

- Recheck the public Apple Silicon download from a fresh Mac after publishing. The Developer ID workflow reuses a tested bundle and requires an Apple ticket plus a separate verification before publication.

## [0.29.0] - 2026-12-01

### Added

- Keep verified funding batches when a provider is unavailable. Retry missing requests or explicitly train on complete markets. A partial funding report records the original request and the inputs the model used.

## [0.28.0] - 2026-12-01

### Changed

- Keep the funding forest selected when coverage is too thin to score a session. Results show the number of signals, fits, trees and later sessions, with guidance for improving coverage.

### Added

- Review earlier monitoring checks at the chosen cutoff. Verified responses record their request dates, checksum, and counts of reported, missing and changed periods. Failed checks leave earlier receipts and certified values available.

## [0.27.0] - 2026-12-01

### Added

- Queue any of the seven saved scenario types with its exact inputs. Cancel or retry the job, reopen its verified result, and keep the job and result when backing up or moving a workspace.
- Test a funding shock against the fitted isolation forest on a scored date. Compare a higher borrowing premium and lower volume separately and together, using the original alert level.

## [0.26.0] - 2026-12-01

### Added

- Run seven scenario calculations from a connected assistant and verify saved results offline. Allow a connection to use a selected scenario case file, and return the same source details, output figures and checksums in the Mac client and browser.

## [0.25.0] - 2026-12-01

### Added

- Grade previously recorded Fed borrowing forecasts against dated public outcomes. The research report checks the saved estimates, records missing outcomes, and applies the forward study's minimum evidence rules.
- Compare two US funding forests using the same historical dates. The additional model includes changes in official repo balances and shows matched checks, missing dates and the signals behind each map score.

## [0.24.0] - 2026-12-01

### Added

- Monitor overnight and open US repo funding and repo funding beyond 30 days with official Office of Financial Research data. Preliminary and final releases keep their own histories, with unavailable amounts and the time each workspace verified the data.

## [0.23.0] - 2026-12-01

### Added

- Compare weekly forecasts of aggregate Fed primary credit using dated US bank balance sheets and Fed borrowing releases. The research command fits boosted trees, checks the same later weeks for each method and exports the source dates, errors and missed surges.
- Browse official U.S. bank closures by year and headquarters state. The FDIC archive combines the current closure list and BankFind, preserves edition receipt times and exports the selected records.

### Changed

- Train liquidity models directly from the model inventory. The map opens on the isolation forest when it has scores and reports how many source fields, signals, training windows and later trading sessions each run used.

## [0.22.0] - 2026-12-01

### Added

- Follow official ECB liquidity coverage, core capital, and problem loan ratios for banks under its direct supervision. Check each quarter's value with its full series code and receipt time.

## [0.21.0] - 2026-12-01

### Changed

- Store imported observations by series, date and revision, with one receipt per import. Read only eligible periods for a historical cutoff and save a new revision without rewriting the full dataset.
- Keep older workspaces readable. Save and restore a portable backup to make a compact copy or to return to an earlier compatible app.

## [0.20.0] - 2026-12-01

### Added

- Fit a monthly forecast from a chosen target and several saved sources, or use the original US payroll, housing and industrial production releases.
- Test boosted trees against four simple rules on identical later dates. Review missing input months, training cutoffs, errors and forecast ranges. Save the inputs or replay the report offline.

## [0.19.0] - 2026-12-01

### Added

- Preview and save a CSV or JSON data source using fields you choose. See the units, missing values and date coverage before saving. Run the same checks on a downloaded response.
- Use the public US Treasury bills feed as a starting point. Retain revisions and receipt times for offline inspection, export and workspace backup. A connected local assistant can read sources and refresh a previously approved source with monitoring permissions.

## [0.18.0] - 2026-12-01

### Added

- Compare one- and three-month growth forecasts for industrial production, housing starts and payroll employment. The study uses the original monthly release archives and reports errors, range coverage, exclusions and uncertainty on matching later dates.
- Run the study from three original workbooks in the Mac app, command line or browser. Save a complete report and replay it offline. Connected assistants can run the same fit from explicitly selected prepared inputs.

## [0.17.0] - 2026-12-01

### Added

- Fit and compare the funding detectors for the United Kingdom. BEACON uses Bank of England rates, rate percentiles, trading volume and Bank Rate to score five sterling signals. The map includes documented UK market episodes, coverage, export and offline replay.
- Open UK funding from the browser's source catalogue and refit from the cached official copy. The local assistant and browser calculation tools can fit the same model and return its receipt.

## [0.16.0] - 2026-12-01

### Added

- Compare portfolio holdings on Mac and in the browser using the June 2025 European Banking Authority disclosure or a local portfolio file. See which institutions and position groups are present, compare their holdings, and check how much meets a threshold you choose.
- Export all pair comparisons to CSV, save and replay the full JSON result, and run the calculation through local assistant tools.

## [0.15.0] - 2026-12-01

### Added

- Follow official BEA estimates of quarterly US output and income. See how an estimate was revised, switch between publication and first local receipt, and export the selected history as CSV or JSON.
- Renew the archive in the Mac and browser apps, preserve it in portable workspace backups, and inspect it through a local assistant with monitoring access.

## [0.14.0] - 2026-12-01

### Added

- Fit an isolation forest to combinations of official funding signals across three sessions. Check its alerts on the map, compare with the two matching methods on the same dates, and inspect how each signal affects the score.
- Read the forest's model card and open or replay its results on Mac, in a WebAssembly browser worker, or through a connected local assistant.

### Changed

- Keep saved monthly research reports readable. Use the funding workbench for model training in the browser.

## [0.13.1] - 2026-12-01

### Fixed

- Show the saved FRED label without changing the checksum of a view at an earlier cutoff.

## [0.13.0] - 2026-12-01

### Added

- Monitor overnight Treasury reverse repo volume directly from the New York Fed on Mac and in the browser. Check accepted amounts, local receipts, and the same series after an offline restart.

### Changed

- Open older FRED observations as saved history. Refresh the New York Fed series for current data under its own source and series identity.

## [0.12.0] - 2026-12-01

### Added

- Inspect three-session funding patterns on the liquidity map. Compare them with a single-session model on the same dates. Earlier fitting and alert-setting periods, source coverage and both scores are available in the replayable report.

### Changed

- Lead with the funding stress map. The historical one-series forecasts keep their technical benchmark and saved-report checks.

## [0.11.0] - 2026-12-01

### Added

- Collect an archive of primary credit from a selected range of official Fed release dates. The archive retains original publication times, receipts and missing releases.
- Compare four weekly US funding methods on the same dates. Inspect the two models' alerts and the simpler rules, see which weeks could be scored, and replay the report offline.

## [0.10.0] - 2026-12-01

### Added

- Rebuild individual liquidity scores from the source data and show the earlier trading sessions that most closely match their combination of funding signals.
- Read archived Fed primary credit releases alongside liquidity research. Check when the balance was public, compare consecutive weekly balances and share an offline archive between Mac and browser.

## [0.9.0] - 2026-11-30

### Added

- Import and inspect SEC corporate filings. Keep amendments, filing dates, reporting periods, and receipt times in portable workspaces.

## [0.8.0] - 2026-11-30

### Added

- Monitor how many more 10-year Treasury futures contracts leveraged funds hold short than long, using the CFTC futures-only report.
- Monitor annual US household debt as a share of GDP using the IMF Global Debt Database.

## [0.7.0] - 2026-11-30

### Added

- Collect official US and euro-area overnight funding histories, train a model using multiple market signals, and check documented stress dates on an interactive map. Replay each report offline.
- Train and replay from the command line or from a local assistant with an explicit grant.

### Changed

- Use the liquidity workbench as the browser training entry point. Existing monthly forecast reports remain replayable.

## [0.6.0] - 2026-11-30

### Added

- Follow quarterly JPMorgan Chase Bank domestic deposits from FDIC BankFind and annual US bank credit to the private sector from the World Bank. Both feeds include their series identifiers, units, source links and local receipts.

### Fixed

- Historical monitoring views now wait for certification. The previous revision remains visible until its replacement is certified. A provider check appears only after it finished.

## [0.5.0] - 2026-11-30

### Added

- A Mac companion for the browser app. A locally signed-in Codex CLI can run BEACON's clearing and fitting tools and return the calculation data alongside its explanation.

## [0.4.1] - 2026-11-30

### Fixed

- Open workspace backups that contain the browser's recorded retrieval time for an official rate. Existing backups still open.
- Check original 6.2.4 snapshot files with the same preparation code on Mac and in the browser.

## [0.4.0] - 2026-11-30

### Added

- Open a March 2023 banking study in the Guide, run the baseline and France funding freeze, and export the prepared data and source rows. The CLI and assistant tools use the same inputs.
- Schedule automatic checks of official feeds while a workspace is open. Review recorded threshold alerts after a restart. Grant a local assistant access to read monitoring or to refresh feeds and change rules.
- Publish verified Apple Silicon app downloads and the study files to GitHub Releases when a version tag is pushed.

## [0.3.0] - 2026-11-30

### Added

- Prepare verified portable exports from BEACON 6.2.4 snapshot, bilateral exposure and job files. The command copies the selected payloads, checks the result with the current importer and saves it in a new folder.

## [0.2.0] - 2026-11-30

### Added

- Browse and filter Hugging Face models without a token. Open a model card and choose a listed serving provider that supports BEACON tools.
- Inspect the price fit's training error, later error, excluded receipts, input checksum and check for use in forced sales. Assistant clients can read model cards and see the same fit check.
- See reported observations without a value in clearing and monitoring details.
- See the current version and changelog in the Guide.

### Changed

- Package the macOS app with the version reported by the executable and verify that the changelog and local assistant server match.
- Explain how to use a signed-in local assistant alongside the option to connect an inference API.

### Fixed

- Correct the notarization command used when Developer ID and notarization credentials are configured.

## [0.1.0] - 2026-11-30

### Added

- Apple Silicon development app and CLI for CSV import, input checks, reviewing earlier data, interbank clearing and replayable exports. Includes a fictional three-bank example.
- Official rates and indicator monitoring, Federal Reserve release headlines, offline cache and local value thresholds.
- Seniority clearing, forced sales, price fitting, funding stress, regulatory measures, network estimates and exposure maps.
- Local backup and restore, selected BEACON 6.2.4 imports, saved clearing jobs and clearing reports in PDF, spreadsheet and replay formats.
- Model inventory, inference-provider connections and a local Model Context Protocol server for BEACON tools.
