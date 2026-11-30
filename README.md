<img src="assets/beacon-mark.png" alt="BEACON Rust logo" width="84">

# BEACON Rust

> **Work in progress (WIP).** BEACON Rust is migrating the BEACON 6.2.4 workflows in reviewed milestones. See the [current milestone reviews](docs/milestone-reviews.md) and [capability parity ledger](docs/capability-parity.md).

An Apple Silicon app for checking local financial data, seeing what was known by a chosen date, and testing how losses move between institutions. Clearing and scenario calculations run on your Mac. The desktop and command line use the same Rust models. Python is used by the test harness to compare results with BEACON 6.2.4. The development bundle runs on macOS 15 or later.

## Try the three-bank example

Download the `BEACON-macos-arm64` artifact from a successful Apple Silicon Actions run. Unwrap the artifact, verify the bundle archive with `shasum -a 256 -c SHA256SUMS.txt`, and extract `BEACON-macos-arm64.zip`. Open `BEACON.app`. The **Guide** opens first and offers a fictional three-bank example you can run offline. The CI build is ad hoc signed for development. [Apple Silicon builds](https://github.com/bnelabs/beacon-rust/actions/workflows/macos.yml)

Select **Open three-bank example**, then **Run clearing** to calculate who can pay. Choose **After revision** and run it again to see what changes when the corrected data arrives. The unpaid amount falls from USD 14 to USD 4. **Save report** creates a new folder with a PDF, a spreadsheet, and files that can replay the calculation. Open **Verification details** for the exact cutoff and input checksum.

To try your own data, choose **Start with your own data** in the Guide. **Save CSV starter files** gives you a working set with a settings file (`manifest.json`) and two CSVs. Keep all three in one folder and select `manifest.json` when you import. You can import the starter files unchanged to test the format.

## CLI

```sh
beacon="$PWD/BEACON.app/Contents/MacOS/beacon"
"$beacon" --help
"$beacon" demo --cutoff 2025-01-06 --output ./early-result
"$beacon" replay ./early-result/result.json

"$beacon" starter-files --output ./starter-data
"$beacon" --db ./sample.redb import fixtures/three-bank/manifest.json
"$beacon" --db ./sample.redb as-of three-bank-example --cutoff "$(date -u +%F)"
"$beacon" --db ./sample.redb run three-bank-example --cutoff "$(date -u +%F)" --output ./imported-result
```

Without `--db`, the app and CLI use `~/Library/Application Support/BEACON/beacon.redb`. Use a new output folder name on each export. A normal import records the current local receipt time, including when you manually import the example files.

Keep private input files in the ignored `local/` directory or outside the checkout. Committed fixtures use synthetic data.

Use **Workspace** to save and verify a portable backup or restore it into a new database. [Backup and restore commands](docs/reviews/migration-release.md#workspace-backup)

Under **Monitoring**, choose **News and releases** to read Federal Reserve monetary policy headlines. Refresh once to save them in the workspace. Later you can read the saved headlines offline or choose a date to see what BEACON had received by then. [Feed review](docs/reviews/news-and-releases.md)

Use **Models** for the fitting workflow, model cards, and saved fit results. In **Connections**, choose a provider such as Hugging Face or copy setup for Codex, Antigravity CLI, Claude Code or OpenCode. These assistants can run BEACON clearing and price-impact fitting with the data you choose. [Model tools and setup](docs/model-tools.md)

The [scenario guide](docs/scenarios.md) covers seniority clearing, coupled fire sales, the funding spiral, balance sheet stress and network estimation. See [monitoring and source contracts](docs/monitoring.md) and [the v1 format and clearing example](docs/offline-format-v1.md) for column definitions, certification rules and the hand calculation. [Migration plan](docs/rust-migration-plan.md) · [Milestone reviews](docs/milestone-reviews.md) · [Pinned BEACON 6.2.4 reference](https://github.com/bnelabs/beacon/tree/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8)
