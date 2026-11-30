# Migration and release process review

The legacy source is BEACON 6.2.4. Migration works from user-supplied exports and preserves the original artifacts for comparison and rollback. The Rust checkout contains synthetic fixtures and reference links. [Pinned source](https://github.com/bnelabs/beacon/tree/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8)

| Process | Original behavior | Migration decision and check |
| --- | --- | --- |
| Certified snapshots | `snapshot.json` stores a canonical fingerprint, a separate frame hash per dataset, a job identifier, capture time, and file references. Parquet is preferred, with CSV as fallback. The original frame digest comes from pandas values and index. | Verify the original manifest identity and each file against a portable byte digest. Retain the legacy fingerprint as evidence alongside the Rust import digest. Preserve schema and row evidence and label the verification basis. Read only the explicitly declared files in the export folder. |
| Observation vintage backfill | The backfill uses the snapshot capture time for certified publications and refuses whole series when repeated dates reveal a panel or another unrepresented grain. The observations API exposes source, revision basis, snapshot ID, region and publication. | Keep the legacy availability basis and captured timestamp. Record Rust import and certification separately. Require an explicit mapping to the full series identity and preserve nulls and entity grain. Quarantine ambiguous historical BIS keys and the legacy repo-rate label. Compare pre- and post-revision as-of results. |
| Exposure vintages | Exposure uploads distinguish an economic date from the upload receipt. A cutoff before that upload returns unavailable. | Preserve both clocks, units and debtor/creditor orientation. Compare by institution ID from an archived declared export. Refuse missing cash or direction when the graph is requested for clearing. |
| Archived jobs and results | A job row holds processing state, parameters, result metadata and timestamps. The workflow can reference separate files for available results. | Preserve the archived terminal status and supported result metadata. Verify declared payload digests. Keep archived runs readable with their original settings and claim scope. Distinguish them in the run history from locally computed results. |
| Local job recovery | The original stores the job row, sends work to Celery, and later stores its task ID. Cancellation depends on a revoke signal. | Persist an attempt before running it, fence late completions, and keep cancellation and interrupted runs visible across restart. Check repeated submission, interruption, cancellation and artifact publication with a fresh local store. |
| Portable backup and restore | The service relies on the server database and filesystem artifacts. | Take a single committed database view. Carry a format version and integrity digest. Restore to a new store and verify earlier as-of answers and monitoring rules. Exercise damaged backups and collisions at the restore destination. |
| Reporting and distribution | The original exports structured results and report files through the backend. The Rust job currently packages an ad hoc signed arm64 development bundle. | Verify CSV and JSON replay, archive compatibility, and the report formats needed by existing workflows. Measure cold start and settled memory from a fresh arm64 app and verify archive integrity before release. |

[Snapshot contract](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/modules/data/snapshots.py) · [Vintage backfill](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/modules/results/vintage_backfill.py) · [As-of observation route](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/api/routes/observations.py) · [Exposure tests](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/tests/test_exposure_vintage.py) · [Job service](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/services/job_service.py)

## Workspace backup

Under **Workspace**, use **Save backup** or **Verify backup** on a local `.beacon-backup` file. **Restore to new file** validates the archive and creates a separate redb workspace. **Open workspace** selects it. Backup schema 1 carries all observation and exposure revisions and their receipts, provider histories, and threshold settings. Credentials stay in macOS Keychain. Scenario JSON and location annotations are separate files.

The backup reads a committed redb snapshot and derives the archive from its stored records. It verifies record identities and the catalogue before writing. Restore checks the version, content digest and data invariants before constructing the database. The new database is staged beside its destination and published atomically to an unused filename. The source remains available in its original location.

```sh
beacon --db workspace.redb backup create checkpoint.beacon-backup
beacon backup verify checkpoint.beacon-backup
beacon backup restore checkpoint.beacon-backup restored.redb
beacon --db restored.redb list
```

Reviewed revision `e39fbb7` on 30 November 2026. **The backup and restore slice passed.** The hosted arm64 suite verified older workspace compatibility, exact as-of certificates at both synthetic cutoffs, threshold recovery, corrupt archive refusal, and collision protection. The fresh bundle also restored a second workspace and returned the same CLI cutoff and monitoring answers. [Apple Silicon evidence](https://github.com/bnelabs/beacon-rust/actions/runs/46405447585)

The M1 Air review saved a backup through the native file panel, restored it into a new file and reopened it in **Workspace**. The output contained one dataset and one monitoring history. With networking denied, the bundled CLI returned byte-identical as-of and threshold responses from the original and restored databases. The review app was closed and the temporary bundle, databases and backup removed.

## Legacy snapshot export

The version 1 export wraps the BEACON 6.2.4 `snapshot.json` object. Each file declaration gives its original `code`, adjacent `filename`, and SHA-256 of the actual file bytes. The manifest identity is checked using the original sorted JSON fingerprint. The stored archive retains the 6.2.4 frame hash and the portable file digest as separate evidence. The legacy frame digest includes the pandas index and encodes a different hash basis. Original disk paths are discarded during import. [Original hashing contract](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/modules/data/snapshots.py#L43-L58)

For a CSV captured with its original index, set `csv.index_columns` to the number of leading index columns. Provide `mapping` with the provider, exact series key, unit, cadence, source and terms, plus `period_column`, `value_column`, and the ordered `entity_columns`. A scalar series has no entity columns. CSV shape and declared date bounds are checked. Blank values stay unavailable and duplicate dates are accepted when their declared entity keys differ. Known ambiguous BIS gap and ratio codes and the old FRED repo-rate label are held for review. An archival file without a supported mapping retains its digest and a review note.

For Parquet from the legacy writer, use `parquet.index_columns` with the names of any stored index fields and the same optional `mapping`. The importer verifies the footer row count and original field order. The mapped columns can use textual dates, dates, or millisecond, microsecond and nanosecond timestamps, primitive numeric observations, and text or integer entity keys. Snappy decoding matches the legacy default. The input uses the same byte-digest and date-bound checks as CSV. [Legacy Parquet writer](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/modules/data/snapshots.py#L297-L318)

Select **Import legacy export** in **Workspace**. The archive retains both the historical certified capture time and the local Rust import time. **Legacy as of** uses the former for historical reproduction. Provider publication remains unknown for these snapshots. Reimport of identical content keeps the same local receipt. Backups carry the mapped rows and verification evidence. Rechecking file digests uses the original payload files. [Synthetic export](../../fixtures/legacy-snapshot/export.json)

```sh
beacon --db workspace.redb legacy import fixtures/legacy-snapshot/export.json
beacon --db workspace.redb legacy list
beacon --db workspace.redb legacy as-of <snapshot-id> --cutoff 2025-01-04
```

Reviewed revision `a540a9e` on 30 November 2026. **The portable CSV snapshot slice passed.** Hosted verification calculated the original canonical fingerprint independently, confirmed idempotent import, and preserved the three panel rows, their entity keys and the missing value. The tests refused a modified payload and an ambiguous mapping. The archived rows returned unchanged from a restored workspace. [Hosted Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46407274628)

The native review imported the portable example and displayed separate capture and Rust import times. Its panel appeared at the exact capture cutoff and was unavailable one second earlier. The review verified all three rows, including two entities at the same period and one unavailable value. A fresh restoration returned byte-identical archive details with networking denied. The native test instance was closed and the isolated files removed.

Reviewed revision `a4338d6` on 30 November 2026. **The Snappy Parquet snapshot slice passed.** The Rust suite generated a Parquet panel with a nanosecond timestamp and a missing value. The fresh signed bundle imported it under the same original snapshot ID and retained the two entity keys, null and timestamp through the historical query. The hosted desktop check measured 1,152 ms to its first usable frame and 104.09 MiB idle RSS with the Parquet reader included. [Hosted Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46410656757)

## Legacy bilateral exposures

Wrap the persisted 6.2.4 `interbank_bilateral_exposures.manifest.json` as `manifest` in the portable version 1 export. Declare the adjacent normalized matrix filename, byte SHA-256 and format under `matrix`. This supports the original Snappy Parquet matrix and a CSV export of the same normalized rows. Use the original column order, `debtor,creditor,amount` with `as_of` when the manifest gives an economic date. Set `orientation` to `debtor_to_creditor` and set `unit` to the independently documented currency, or leave it undeclared. [Synthetic export](../../fixtures/legacy-exposure/export.json) · [Original matrix and manifest writer](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/services/bilateral_exposure_store.py#L689-L745)

The import checks the archived bytes, directed rows, institution list, gross notional and the consistency of legacy count and duplicate evidence. The original upload hash is retained as legacy evidence. The original upload bytes are needed to recheck that hash. The archive carries the separate economic time, historical upload time and receipt into the Rust workspace. Historical inspection selects the most recent matrix uploaded by the requested institution at the cutoff. The economic time falls back to upload time for an undated original. Use the regular certified input workflow to supply currency, source terms and endowments for clearing. [Original historical query](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/services/bilateral_exposure_store.py#L919-L975)

In **Workspace**, select **Import legacy exposures**, then use **Exposure as of (UTC)** and **Inspect vintage**. The archive travels in portable workspace backups.

```sh
beacon --db workspace.redb legacy exposure import fixtures/legacy-exposure/export.json
beacon --db workspace.redb legacy exposure list
beacon --db workspace.redb legacy exposure as-of "Synthetic Reporting Desk" --cutoff 2025-01-02
```

Reviewed revisions `8d00ce1` and `39c5bd6` on 30 November 2026. **The historical exposure import passed.** The bundled CLI returned A's obligation to B as USD 15 one nanosecond before the restatement and USD 21 at the exact upload time. It refused conflicting evidence at an existing upload time. The restored workspace returned the same archived rows. The M1 Air review displayed economic and upload times separately, three directed edges, and USD 27 gross, then showed the network as unavailable one second before the upload. [Hosted Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46412235693)

## Legacy jobs and result files

The portable job export wraps a completed or failed 6.2.4 job response in `job`, with a short `instance` label that identifies the original deployment without a server path or hostname. A completed job can have no separate files. For a job with files, declare each adjacent `filename`, `sha256` and `byte_size` in `artifacts`. Supported attachment extensions are JSON, CSV, Parquet, PDF, XLSX, text and Markdown, with 64 MiB total per job. The importer verifies and stores the exact bytes. It reads only the named adjacent regular files, independent of path references in the old result. [Original job response](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/schemas/job.py#L19-L34) · [Original report artifact lookup](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/api/routes/reports_v2.py#L42-L48) · [Synthetic job export](../../fixtures/legacy-job/export.json)

The job summary retains its original state and timestamps, settings, result metadata and errors. A 6.2.4 cancellation appears as the original failed state with its cancellation message. Rust calculates the archive identity from the declared instance and original job ID. Repeat import preserves its first Rust receipt. A conflicting export for that identity is refused. In **Jobs**, import the manifest and use **Save a copy** to retrieve any verified result file. Backups retain the read-only record and attachments. [Original cancellation state](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/services/job_service.py#L146-L170)

```sh
beacon --db workspace.redb legacy job import fixtures/legacy-job/export.json
beacon --db workspace.redb legacy job list
beacon --db workspace.redb legacy job show <archive-id>
beacon --db workspace.redb legacy job extract <archive-id> summary.json saved-summary.json
```

Reviewed revision `39c5bd6` on 30 November 2026. **The archived job and result-file import passed.** The bundled CLI rejected a changed file and a symbolic link, preserved the first import time on repeat, and recovered the exact file after backup and restore. The M1 Air review imported job 42, displayed its original completed state and quality score of 0.92, and saved the attached JSON byte for byte. The review instance was quit and its temporary bundle and database removed. [Hosted Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46413325409)

## Saved clearing jobs

On **Clearing**, inspect a vintage and select **Queue run** to save those exact data and settings for later. In **Jobs**, select **Process queue**. You can cancel a waiting or running job, retry a failed or interrupted job, and open or export a completed result. A retry uses the same saved input and creates a new history entry.

One worker processes a workspace at a time. The worker saves the start before it calculates. When the workspace is reopened without a live worker, an abandoned running job becomes interrupted. A late result cannot replace a cancellation. The completion and replayable result are saved together. Backups preserve the queue, its inputs and completed results.

```sh
beacon --db workspace.redb job submit --example --cutoff 2025-01-06
beacon --db workspace.redb job work
beacon --db workspace.redb job list
beacon --db workspace.redb job result 1 --output saved-run
```

Reviewed revision `2dd7b54` on 30 November 2026. The hosted checks recovered a running job only after its worker lock was released, retried the exact saved request, and refused a late result after cancellation. A fresh bundle verified repeat submission, queued cancellation, exact replay and job results after workspace restore. On the M1 Air, the first example job finished with USD 14 unpaid and zero remaining solver error. A later job stayed canceled in the history. Both states and the first result were readable after quitting with network access denied. [Hosted Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46415479964)

## Clearing reports

Select **Save report** after a clearing run to create one folder with a printable PDF, an Excel workbook, and the JSON and CSV replay files. The PDF shows the main results and largest unpaid amounts. The workbook includes each institution, the direction and amount of its obligations, the cutoff and both input and scenario digests. BEACON writes all four files to a new folder once all formats are ready.

The original platform summary exposed job and source counts in a JSON download. Its detailed reports were linked to a particular legacy job and could read an adjacent time-series file. The Rust clearing report uses the verified result file itself, so a report can be recreated after moving it to another workspace. The archive keeps original result attachments for comparison. [Legacy summary export](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/api/routes/reports.py#L50-L73) · [Legacy detailed report](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/api/routes/reports_v2.py#L262-L292)

```sh
beacon report saved-run/result.json --output clearing-report
```

Reviewed revision `715fa2d` on 30 November 2026. The hosted bundle passed report and workbook checks with the sample USD 14 shortfall and verified replay. An M1 Air extracted the checksum-verified ARM64 bundle, created the sample result and report with network access denied, and rendered the one-page PDF. The summary, table, and both checksums fit on the page. [Hosted Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46422537649)

## Release measurement

Run the bundled `beacon desktop-check` to open a fresh temporary workspace using the normal desktop renderer. Readiness is the first frame with workspace data loaded and controls enabled. The probe samples process resident memory after two seconds of settled time, closes the app, and removes the temporary workspace. It prints the elapsed milliseconds and resident bytes as JSON. The hosted workflow runs the probe wherever its arm64 runner has a macOS GUI session. The migration targets are a two-second startup and at most 200 MiB settled resident memory.

Reviewed revision `ea204f0` on 30 November 2026. The hosted runner reached its first usable frame in 1,637 ms and used 107.50 MiB after two idle seconds. A new checksum- and signature-verified extraction on the M1 Air measured 329 ms and 165.33 MiB in a normal macOS session. The probe closed the native window and removed its data. The isolated bundle was then removed. The measurements cover an empty workspace and the ad hoc signed development artifact. [Hosted launch measurement](https://github.com/bnelabs/beacon-rust/actions/runs/46409022636)

The packaging script supports a distribution build when the hosted runner has both an organization-owned Developer ID Application identity and an Apple notarization profile. It enables the hardened runtime, sends the signed bundle for Apple review, attaches the accepted ticket, and verifies the final app before creating the ZIP checksum. The development workflow uses its ad hoc signing path. No distribution credentials were configured during this review. Final distribution still needs those credentials and a clean-account launch of the signed archive. [Apple distribution signing and notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution) · [Command-line notarization steps](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow)
