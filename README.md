<img src="assets/beacon-mark.png" alt="BEACON Rust logo" width="84">

# BEACON Rust

> **Work in progress (WIP).** BEACON Rust is migrating the BEACON 6.2.4 workflows in reviewed milestones. See the [current milestone reviews](docs/milestone-reviews.md) and [capability parity ledger](docs/capability-parity.md).

An Apple Silicon app for checking local financial data, seeing what was known by a chosen date, and testing how losses move between institutions. Clearing and scenario calculations run on your Mac. The desktop and command line use the same Rust models. Python is used by the test harness to compare results with BEACON 6.2.4. The development bundle runs on macOS 15 or later.

## Try the three-bank example

Download the `BEACON-macos-arm64` artifact from a successful [Apple Silicon Actions run](https://github.com/bnelabs/beacon-rust/actions/workflows/macos.yml). Unwrap the artifact, verify the bundle archive with `shasum -a 256 -c SHA256SUMS.txt`, and extract `BEACON-macos-arm64.zip`. Open `BEACON.app` and select **Open three-bank example**. The CI build is ad hoc signed for development.

Start with **Before revision**, run clearing, and compare it with **After revision**. Both the revised rate and the full revised network become visible on 8 January 2025, when the example simulates receiving them. Total shortfall falls from USD 14 to USD 4. **Export JSON and CSV** creates a new folder containing the input, assumptions, solver settings, and results. Use **Import CSV dataset** to select your own manifest with its two adjacent CSV files.

## CLI

```sh
beacon="$PWD/BEACON.app/Contents/MacOS/beacon"
"$beacon" --help
"$beacon" demo --cutoff 2025-01-06 --output ./early-result
"$beacon" replay ./early-result/result.json

"$beacon" --db ./sample.redb import fixtures/three-bank/manifest.json
"$beacon" --db ./sample.redb as-of three-bank-example --cutoff "$(date -u +%F)"
"$beacon" --db ./sample.redb run three-bank-example --cutoff "$(date -u +%F)" --output ./imported-result
```

Without `--db`, the app and CLI use `~/Library/Application Support/BEACON/beacon.redb`. Use a new output folder name on each export. A normal import records the current local receipt time, including when you manually import the example files.

Keep private input files in the ignored `local/` directory or outside the checkout. Committed fixtures use synthetic data.

Use **Workspace** to save and verify a portable backup or restore it into a new database. [Backup and restore commands](docs/reviews/migration-release.md#workspace-backup)

Use **Connections** to choose a model provider or connect an existing Codex or Antigravity client. The assistant can call BEACON's calculation tools for clearing and price-impact fitting. Start with the sample data, then choose any local inputs you want to make available. [Model tools and setup](docs/model-tools.md)

The [scenario guide](docs/scenarios.md) covers seniority clearing, coupled fire sales, the funding spiral, balance sheet stress and network estimation. See [monitoring and source contracts](docs/monitoring.md) and [the v1 format and clearing example](docs/offline-format-v1.md) for column definitions, certification rules and the hand calculation. [Migration plan](docs/rust-migration-plan.md) · [Milestone reviews](docs/milestone-reviews.md) · [Pinned BEACON 6.2.4 reference](https://github.com/bnelabs/beacon/tree/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8)
