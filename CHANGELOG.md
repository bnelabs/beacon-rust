# Changelog

BEACON Rust uses [Semantic Versioning](https://semver.org/). During the work-in-progress 0.x series, minor releases mark new capabilities or compatibility changes. Patch releases fix problems within a minor release. The CLI, local assistant server and macOS app draw their version from the Cargo workspace. The separate macOS build number identifies a packaged build.

## [Unreleased]

### Changed

- Put the release type first in the repo selector. Round dollar amounts in the monitoring summary to three decimal places.

## [0.29.0] - 2026-12-01

### Added

- Keep verified funding batches when a provider is unavailable. Retry missing requests or explicitly train on complete markets. The exported report records the coverage the user requested.

## [0.28.0] - 2026-12-01

### Changed

- Keep the funding forest selected when it has no scores. Show its actual fitting, alert-setting and later scoring dates in the results.

### Added

- Review provider checks at the selected cutoff. See which dates were requested, what the verified response contained and whether a later attempt failed. The receipts travel with the workspace and are available to connected assistants.

## [0.27.0] - 2026-12-01

### Added

- Check how the fitted isolation forest responds to a higher borrowing premium and lower volume on the same scored date. Compare the separate and combined effects and show the combined check on the map.
- Save scenario input files in the calculation queue. Cancel, retry, restore and reopen the verified results in the original scenario view.

## [0.26.0] - 2026-12-01

### Added

- Give connected agents the same scenario summaries and checksums as the Mac client. Save scenario inputs for a Mac connection and verify a saved calculation with the browser's tools.

## [0.25.0] - 2026-12-01

### Added

- Train and compare US funding forests using New York Fed rates and trades and two additional repo balance signals from the Office of Financial Research. Read the matches on the map and reopen the saved comparison offline.

## [0.24.0] - 2026-12-01

### Added

- Follow preliminary and final US repo balances from the Office of Financial Research. Find the four series in Data sources, check the receipts, and reopen the same histories offline.

## [0.23.0] - 2026-12-01

### Browser preview

- Start liquidity training from the browser home screen. The map opens on the isolation forest when it has scores and shows the number of source fields, signals, training windows and later trading sessions used.
- Open U.S. bank failures from Data sources. Refresh both official FDIC datasets, filter by closing year and headquarters state, and export the selected closures. The checked edition reopens offline.
- Show the number of solver steps after calculating the banking study.

## [0.13.1] - 2026-12-01

### Fixed

- Show the saved FRED label without changing the checksum of a view at an earlier cutoff.

## [0.13.0] - 2026-12-01

### Added

- Refresh overnight Treasury reverse repo volumes directly from the New York Fed. The browser keeps checked amounts for earlier cutoffs and offline review.

### Changed

- Read existing FRED observations through saved history. Choose the New York Fed feed to refresh the original publisher's operations.

## [0.12.0] - 2026-12-01

### Added

- Inspect three-session funding patterns and the matched single-session comparison on the liquidity map. Replay both methods offline.

### Changed

- Lead with the funding stress map. The older one-series fit appears under technical research benchmarks.

## [0.11.0] - 2026-12-01

### Added

- Compare four weekly US funding methods using a saved market report and dated Fed borrowing releases.
- Add the official 2018–2026 borrowing archive and replay weekly results offline.

## [0.10.0] - 2026-12-01

### Added

- Show the eight closest earlier sessions behind a daily funding score.
- Check dated Fed borrowing releases, import more official HTML pages and export an archive the Mac app can open offline.

## [0.9.0] - 2026-11-30

### Added

- Import SEC corporate filings on the browser. Inspect the filing, period, and local receipt, and reopen a workspace with older submissions offline.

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
