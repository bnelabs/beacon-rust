# BEACON capability parity

The migration baseline is BEACON 6.2.4 at `2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8`. Each milestone review links the Rust entry points and the evidence for the capabilities it adds. The replacement review checks every reachable workflow below and records any unresolved differences for the owner to decide. [Original interface](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/README.md) · [API inventory](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/docs/api-endpoints.md) · [Reachability census](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/tests/test_reachability.py)

| Original workflow | Migration track | Parity evidence |
| --- | --- | --- |
| Dashboard and Data Sources, collection pipeline, data catalogue, source configuration, quality gates, notifications and alert rules | Monitoring and release | Compare selectable sources by exact series key, unit, coverage, stale and refusal states. Verify sync progress, restart, threshold alerts, and access to certified offline data. [Source coverage](reviews/source-catalogue.md) |
| Data Explorer, observation vintages, bilateral exposures and historical data quality | Offline slice, monitoring and migration | Verify identical observation periods, revisions, grain, nulls, orientation and timestamps against supported legacy artifacts. Inspect source and quality evidence from the displayed value. |
| Risk Map, country profiles, institution analysis, exposure arcs and estimated networks | Scenario depth | Compare geographic and table views, measured and estimated vintages, uncertainty, and per-institution results with pinned cases. |
| Scenario builder, clearing, liquidity spiral, coupled fire sales, regulatory translation and portfolio overlap | Scenario depth | Match declared channels, settings, bounds, defaults, losses and residuals. Verify replay with the exact input and settings. |
| Model catalogue, model performance, predictions, Student-t regime nowcast, conformal intervals and ensemble uncertainty | Forecast evidence and migration | Preserve archived outputs with provenance, methodology and caveats. Compare current forecasts on a frozen point-in-time holdout against simple baselines before operational use. |
| Backtesting, CPCV, GARCH comparisons, stress-event metrics, causal discovery, latent scenarios and counterfactuals | Scenario depth and forecast evidence | Match selectable settings and archived workflow results. Evaluate research workflows with controlled fixtures and retain an explicit status and evidence for each. |
| Jobs, recovery, results, reports, global search, settings and system diagnostics | Monitoring and release | Verify durable lifecycle and recovery, accessible history, search across relevant views, and inspectable diagnostics. Compare CSV, JSON, PDF and XLSX deliverables with supported original workflows. |

The original adapter registry covers CSV, FRED, ECB, BIS, NY Fed, FDIC, IMF, World Bank, CFTC, BoE, SEC EDGAR, ECB Banking, AI4Risk, Yahoo Finance, Alpha Vantage, FMP, Kaggle and Custom API. Rust monitoring uses official feeds from the ECB, BIS, New York Fed, BoE, BLS, FDIC, World Bank, CFTC and IMF. It opens saved FRED history as well as Federal Reserve Board releases and SEC corporate filing imports. The coverage review records access conditions, series coverage and runtime evidence for each adapter. [Original registry](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/plugins/__init__.py#L33-L87) · [Rust coverage](reviews/source-catalogue.md)

## Process review method

For each migrated feature, trace the pinned entry points, inputs and units, provider or storage dependencies, outputs, and failure behavior. Record the specific operator outcome and the evidence that it worked in the original. Choose **retain**, **improve**, or **rewrite** based on fitness for the native workflow. Document the reason and compare the result against a pinned case or independent calculation. A redesign retains the operator outcome and makes any changed assumptions, quality rules or limitations visible in the review.

Production code uses Rust, C or C++. Python supports tests and comparisons with the original reference. The reviews distinguish behavior observed in the native bundle, fixture coverage, and live or credentialed coverage that remains open. [Offline and monitoring reviews](milestone-reviews.md)

## Desktop experience

Use a small set of destinations for the running workflows. Keep the overview focused on data status and the next action. A first-time user can open the labeled example, see a result in its units, and find the original records and export from the same screen. Clear empty, unavailable and stale states explain which action is available.

In the same workflows an experienced user can provide an exact UTC cutoff, verify provider dimensions and observation vintages, inspect the input certificate, adjust declared assumptions, and replay the exported result. Keyboard navigation and visible focus apply to both paths. Use concise labels, tabular numbers, and chart or map detail where that adds information.

Each UI review exercises the first-run path and one expert path on a fresh arm64 bundle. It checks keyboard operation, timestamps, units, unavailable data, details at the normal window size, and recovery after a failed import or refresh. The release review checks the complete workflow inventory and the supported export formats.

For each migrated workflow, compare the original and Rust behavior on the same inputs. Record which data was available at the check date, the number of expected and available records, missing values and rejected inputs. Check the result, reproducible export, elapsed time and peak memory where the operation is large enough to measure. Forecast comparisons use a separate period after training and simple benchmarks set in advance.

Record the app, command-line and assistant entry points for each capability. Check that an assistant gets the same result and receipt as the app. Test input validation, refusal outside the selected data scope, cancellation or retry where relevant, and any setting the assistant can change. Track each missing tool as a capability gap.

The [portfolio overlap review](reviews/portfolio-overlap.md) covers common holdings, concentration, the holder threshold, and parity on official EBA data. Use the [first-run walkthrough](reviews/first-run.md) for the Guide, clearing, imports and report save. The [training and connectivity review](reviews/training-and-connectivity.md) covers training results, compute, data quality and signed-in assistant clients. The [news and releases review](reviews/news-and-releases.md) records permissions, saved fields and how any forecast use will be evaluated.
