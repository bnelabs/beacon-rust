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

## Prepare an export from BEACON 6.2.4

Save a copy of the original files from the old installation. Keep each snapshot's table files beside its `snapshot.json`. Keep a bilateral exposure's stored matrix beside its manifest. For a job, save the response JSON and choose any associated report files you want to keep. Use a different output folder name for each command. [Original snapshot writer](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/modules/data/snapshots.py#L248-L310) · [Original exposure writer](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/services/bilateral_exposure_store.py#L689-L746) · [Original job response](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/schemas/job.py#L19-L34)

```sh
beacon legacy export snapshot original/snapshot.json --output archived-snapshot
beacon legacy export exposure original/interbank_bilateral_exposures.manifest.json --output archived-exposure
beacon legacy export job original/job-response.json --instance old-workspace \
  --attach original/summary.json --output archived-job
```

Each command creates a portable version 1 `export.json` and copies the associated files byte for byte. The current importer checks the prepared folder before the command publishes it. Preparation reads regular files, keeps the originals untouched, and works offline without a workspace. The output folder must be new. The folder can contain private records, so keep it with your local data.

For a snapshot, the command takes each recorded filename from the original manifest and looks for it beside that manifest. It leaves the original machine paths out of the portable manifest. For exposures, `--matrix FILE` can point to a separately saved copy of the normalized CSV or Parquet. Use `--unit USD`, or another supported currency, only when the original units are known. For a job, repeat `--attach FILE` to copy additional result files. Paths held inside a job result are preserved as metadata.

Reviewed 0.3.0 at `b91c925` on 30 November 2026. **The read-only export slice passed.** The hosted bundle prepared and reimported original-shaped CSV and Snappy Parquet snapshots, two exposure vintages, and a finished job with a result file. It preserved the stored Parquet index, missing value and nanosecond cutoff. The checks refused an outside file reference, a symbolic link, a size mismatch, a running job and a destination that already existed. [Hosted Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46448085969)

On the M1 Air, the checksum- and signature-verified bundle prepared all three export types and imported them with networking denied. The snapshot was unavailable before capture and contained three panel rows at the exact cutoff. A new workspace restored the same snapshot and exposure answers and recovered the job attachment byte for byte. Every original file retained its checksum. The test used fictional data in an isolated folder.

## Legacy snapshots

The version 1 export wraps the BEACON 6.2.4 `snapshot.json` object. Each file declaration gives its original `code`, adjacent `filename`, and SHA-256 of the actual file bytes. The manifest identity is checked using the original sorted JSON fingerprint. The stored archive retains the 6.2.4 frame hash and the portable file digest as separate evidence. The legacy frame digest includes the pandas index and encodes a different hash basis. Original disk paths are discarded during import. [Original hashing contract](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/modules/data/snapshots.py#L43-L58)

To make a table queryable, pass `--mappings mappings.json` during export. The file is a JSON object keyed by the exact dataset code in the original manifest. Each mapping defines the data provider, the full series key, the unit, and which columns contain the dates, values and any entity identifiers. Here's a fictional example.

```json
{
  "EXAMPLE_PANEL": {
    "provider": "Example",
    "series_key": "EXAMPLE.RATIO",
    "unit": "percent",
    "cadence": "daily",
    "source": "Fictional data archive",
    "terms": "Synthetic data",
    "period_column": "Date",
    "value_column": "Value",
    "entity_columns": ["Entity"]
  }
}
```

For a series without entity identifiers, use `"entity_columns": []`. The exporter checks the CSV fields against the declared data columns and records any leading row index fields. For Parquet it reads physical index field names from the pandas metadata when present. It checks the original data fields and row count. Mapped data can use textual dates, structured dates or timestamps through nanosecond precision, numeric observations, and text or integer entity keys as appropriate to the format. Blank observations stay unavailable. Multiple rows on the same date keep their declared entity keys. Known ambiguous BIS codes and the old FRED repo-rate label are marked for review. Tables without a mapping keep their original bytes, shape checks and a review note. [Parquet index metadata](https://arrow.apache.org/docs/python/pandas.html#handling-pandas-indexes) · [Legacy CSV and Parquet writer](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/modules/data/snapshots.py#L297-L318)

Select **Import legacy export** in **Workspace**. The archive retains both the historical certified capture time and the local Rust import time. **Legacy as of** uses the former for historical reproduction. Provider publication remains unknown for these snapshots. Reimport of identical content keeps the same local receipt. Backups carry the mapped rows and verification evidence. Rechecking file digests uses the original payload files. [Synthetic export](../../fixtures/legacy-snapshot/export.json)

```sh
beacon --db workspace.redb legacy import archived-snapshot/export.json
beacon --db workspace.redb legacy list
beacon --db workspace.redb legacy as-of <snapshot-id> --cutoff 2025-01-04
```

Reviewed revision `a540a9e` on 30 November 2026. **The portable CSV snapshot slice passed.** Hosted verification calculated the original canonical fingerprint independently, confirmed idempotent import, and preserved the three panel rows, their entity keys and the missing value. The tests refused a modified payload and an ambiguous mapping. The archived rows returned unchanged from a restored workspace. [Hosted Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46407274628)

The native review imported the portable example and displayed separate capture and Rust import times. Its panel appeared at the exact capture cutoff and was unavailable one second earlier. The review verified all three rows, including two entities at the same period and one unavailable value. A fresh restoration returned byte-identical archive details with networking denied. The native test instance was closed and the isolated files removed.

Reviewed revision `a4338d6` on 30 November 2026. **The Snappy Parquet snapshot slice passed.** The Rust suite generated a Parquet panel with a nanosecond timestamp and a missing value. The fresh signed bundle imported it under the same original snapshot ID and retained the two entity keys, null and timestamp through the historical query. The hosted desktop check measured 1,152 ms to its first usable frame and 104.09 MiB idle RSS with the Parquet reader included. [Hosted Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46410656757)

## Legacy bilateral exposures

The export carries the original 6.2.4 manifest and an independent checksum for the adjacent normalized matrix. It supports the original Snappy Parquet matrix and a CSV of the same normalized rows. The matrix follows the original column order `debtor,creditor,amount`, with `as_of` when the manifest gives an economic date. An edge is the amount its debtor owes its creditor. The currency can remain unknown unless independently documented. [Synthetic export](../../fixtures/legacy-exposure/export.json) · [Original matrix and manifest writer](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/services/bilateral_exposure_store.py#L689-L745)

The import checks the archived bytes, directed rows, institution list, gross notional and the consistency of legacy count and duplicate evidence. The original upload hash is retained as legacy evidence. The original upload bytes are needed to recheck that hash. The archive carries the separate economic time, historical upload time and receipt into the Rust workspace. Historical inspection selects the most recent matrix uploaded by the requested institution at the cutoff. The economic time falls back to upload time for an undated original. Use the regular certified input workflow to supply currency, source terms and endowments for clearing. [Original historical query](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/services/bilateral_exposure_store.py#L919-L975)

In **Workspace**, select **Import legacy exposures**, then use **Exposure as of (UTC)** and **Inspect vintage**. The archive travels in portable workspace backups.

```sh
beacon --db workspace.redb legacy exposure import archived-exposure/export.json
beacon --db workspace.redb legacy exposure list
beacon --db workspace.redb legacy exposure as-of "Synthetic Reporting Desk" --cutoff 2025-01-02
```

Reviewed revisions `8d00ce1` and `39c5bd6` on 30 November 2026. **The historical exposure import passed.** The bundled CLI returned A's obligation to B as USD 15 one nanosecond before the restatement and USD 21 at the exact upload time. It refused conflicting evidence at an existing upload time. The restored workspace returned the same archived rows. The M1 Air review displayed economic and upload times separately, three directed edges, and USD 27 gross, then showed the network as unavailable one second before the upload. [Hosted Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46412235693)

## Legacy jobs and result files

The portable job export wraps a completed or failed 6.2.4 job response and uses a short `instance` label for the original deployment. A job may have no separate files. BEACON copies each selected attachment and records its filename, checksum and size. Supported extensions are JSON, CSV, Parquet, PDF, XLSX, text and Markdown. Limits are 32 attachments and 64 MiB total per job. The importer verifies and stores the exact bytes from the named adjacent files. [Original job response](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/schemas/job.py#L19-L34) · [Original report artifact lookup](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/api/routes/reports_v2.py#L42-L48) · [Synthetic job export](../../fixtures/legacy-job/export.json)

The job summary retains its original state and timestamps, settings, result metadata and errors. A 6.2.4 cancellation appears as the original failed state with its cancellation message. Rust calculates the archive identity from the declared instance and original job ID. Repeat import preserves its first Rust receipt. A conflicting export for that identity is refused. In **Jobs**, import the manifest and use **Save a copy** to retrieve any verified result file. Backups retain the read-only record and attachments. [Original cancellation state](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/services/job_service.py#L146-L170)

```sh
beacon --db workspace.redb legacy job import archived-job/export.json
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

The 0.3.0 development bundle measured 367 ms and 170.36 MiB on the M1 Air. The hosted runner measured 2,441 ms and 130.17 MiB. Idle memory remains within the initial limit on both systems. The hosted launch exceeded the two-second target in this run. [0.3.0 launch measurement](https://github.com/bnelabs/beacon-rust/actions/runs/46448085969)

The packaging script supports a distribution build when the hosted runner has both an organization-owned Developer ID Application identity and an Apple notarization profile. It enables the hardened runtime, sends the signed bundle for Apple review, attaches the accepted ticket, and verifies the final app before creating the ZIP checksum. The development workflow uses its ad hoc signing path. No distribution credentials were configured during this review. Final distribution still needs those credentials and a clean-account launch of the signed archive. [Apple distribution signing and notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution) · [Command-line notarization steps](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow)

The tagged 0.2.0 and 0.3.0 development releases now carry their exact hosted Apple Silicon bundles and SHA-256 files. Each archive downloaded without authentication and matched the hosted artifact byte for byte. The app signature, architecture, minimum macOS version and displayed version passed on the M1 Air. For future tags, the hosted build requires the tag to be on `main`, checks that its version matches the executable, and publishes the bundle after the full suite passes. [0.3.0 download](https://github.com/bnelabs/beacon-rust/releases/tag/v0.3.0) · [0.3.0 hosted checks](https://github.com/bnelabs/beacon-rust/actions/runs/46450319414)

### CSV import and launch in the 0.8.0 review

The hosted Apple Silicon run at `761111c` imported 64,000 fictional observations across 32 series and two three-bank network editions. The 3.39 MB observation CSV took 715 ms to certify and save in a new workspace, with 192.17 MiB peak resident memory. An exact repeat took 358 ms and 159.67 MiB peak, and it added zero records. The logical workspace file size was 128.07 MiB. The benchmark measures two separate packaged CLI processes and cleans up its fixtures after the check. [Hosted import benchmark](https://github.com/bnelabs/beacon-rust/actions/runs/46510480516)

The same build's local M1 Air probe reached the first usable frame in 368 ms and used 171.03 MiB of settled memory. The hosted probe measured 2,492 ms and 130.70 MiB. Hosted startup exceeded the two-second target on this run. [Hosted launch comparison](https://github.com/bnelabs/beacon-rust/actions/runs/46510480516)

The 0.8.0 build at `891711b` repeated the benchmark. The new import took 421 ms and peaked at 175.27 MiB. The repeat took 261 ms, peaked at 154.14 MiB, and added zero records. This hosted runner reached the first frame in 1,248 ms and settled at 109.91 MiB. The exact archive reached the first frame in 359 ms and settled at 167.42 MiB on the M1 Air. The check closed the app and removed its temporary workspace. The public ZIP downloaded without authentication and matched the tested archive byte for byte. **The build passed for a development release.** [0.8.0 hosted comparison](https://github.com/bnelabs/beacon-rust/actions/runs/46517091068) · [Public app and checksum](https://github.com/bnelabs/beacon-rust/releases/tag/v0.8.0)

### SEC company filings in 0.9.0

The Apple Silicon run at `8cf9abe` verified that company filings and their original receipt times survive the existing workspace backup. An offline restore on the M1 Air returned the same filing results and earlier cutoff. Its fresh bundle reached the first frame in 355 ms and used 168.06 MiB of settled memory before closing. The hosted runner reached the first frame in 1,846 ms. The public ZIP matched the tested arm64 archive byte for byte. **The bundle passed for a development release.** [Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46521465795) · [0.9.0 download and checksum](https://github.com/bnelabs/beacon-rust/releases/tag/v0.9.0)

### Weekly funding and first launch in 0.11.0

The tested 0.11.0 bundle reproduced a browser report with 363 scored weeks and 448 Fed releases on an M1 Air. The command line and local assistant repeated the comparison offline and matched its input digest. The fresh application reached the first frame in 349 ms and settled at 168 MiB before closing. The unauthenticated public download matched the tested archive byte for byte. [Apple Silicon checks](https://github.com/bnelabs/beacon-rust/actions/runs/46538188052) · [Published release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.11.0)

The public download also opened through Launch Services on a new GitHub-hosted Mac with an empty user workspace. It created its default local store, and the release check closed the app before running and replaying the offline three-bank example. The release files were downloaded without the browser quarantine label. The notarized distribution check requires an organization Developer ID and Apple's ticket. [Fresh Mac account check](https://github.com/bnelabs/beacon-rust/actions/runs/46540032994) · [Hosted runner environment](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)

## Imported data storage

The 0.20.0 benchmark stored 64,000 observations from a 3,392,681-byte CSV in a 134,291,456-byte workspace. The earlier layout saved an entire dataset as one value. Every row contained its own copy of the same import receipt. A new revision rewrote the entire value. [0.20.0 hosted measurements](https://github.com/bnelabs/beacon-rust/actions/runs/46582106940)

The 0.21.0 layout saves each manifest and import receipt once. It indexes observations by series, date and revision. An as-of lookup reads only periods through the cutoff and selects the latest available revision using the existing receipt and publication rules. A revision, its receipt, and any catalogue changes commit together. An exact repeat keeps the existing receipts.

The app reads older workspaces as they are. An import with new records converts the updated dataset in the same transaction. To reclaim allocated disk space, save a portable backup and restore it to a new workspace. A 0.20.0 installation can restore the same portable backup into its own new file. Portable backups use schema 1 and the same inputs produce the same as-of certificates. If an older backup lists rows out of order, the restored copy preserves that export order using the original layout for that dataset.

The hosted comparison uses the published 0.20.0 archive and the candidate on the same Apple Silicon runner. It records elapsed time and peak memory for a fresh import, an exact repeat, an earlier cutoff and eight one-row revisions. The gate requires the candidate to use less than a quarter of the previous logical workspace size after a repeat and less than a quarter of its allocated space after the revisions. A separate small check opens a workspace created by 0.20.0, preserves a second dataset and a monitoring threshold, validates a one-nanosecond publication boundary, rejects a conflicting revision without saving partial rows, and restores the candidate's backup with both versions.

### Verified measurements

The hosted build at `2e111ad` passed both storage limits and the workspace upgrade checks. The full suite, pinned upstream comparisons, scenario benchmarks, bundle checks and earlier-cutoff checks also passed. Its first usable frame appeared after 1,545 ms with 110.33 MiB settled resident memory after two idle seconds. [Hosted Apple Silicon build and measurements](https://github.com/bnelabs/beacon-rust/actions/runs/46587371841)

| Same-runner measurement for 64,000 observations | 0.20.0 | 0.21.0 |
| --- | ---: | ---: |
| Workspace file size after the initial import and repeat | 128.07 MiB | 4.50 MiB |
| Disk space allocated after eight one-row revisions | 64.10 MiB | 8.89 MiB |
| Fresh import elapsed time | 532 ms | 217 ms |
| Fresh import peak memory | 208.41 MiB | 24.66 MiB |
| Earlier cutoff elapsed time, zero visible rows | 172 ms | 21 ms |
| Median time for one revision import | 329 ms | 17 ms |

On an M1 Air, the exact packaged binary ran the workspace upgrade test with networking denied. The fresh app opened the imported March 2023 BIS study through **Clearing** and paid all USD 1.53852 trillion due from 90 claims across 10 banking systems. The public WebAssembly engine verified the Mac backup, matched the historical view and replayed the run. The Mac restored the browser backup and reproduced the original cutoff and certificate. A separate three-bank backup kept its original row order on re-export. The review copy was closed after the check. [March 2023 source and assumptions](../../examples/bis-march-2023/README.md)

**Release decision.** The 0.21.0 workspace layout passed for the development preview. The independent release check downloaded the public archive without authentication, verified its SHA-256 and arm64 app, and launched it in a fresh macOS account. The archive SHA-256 is `7f088bbcb50e8b1e1959df8d862c896cbbf1d08f1c346719443518321e89ae38`. Apple notarization requires an organization signing identity and notarization credentials. [Public download check](https://github.com/bnelabs/beacon-rust/actions/runs/46589191087) · [0.21.0 download](https://github.com/bnelabs/beacon-rust/releases/tag/v0.21.0)

## Developer ID distribution

Reviewed revision `720b2b6` on 1 December 2026. The hosted signing workflow takes the archive from a successful Apple Silicon run on `main` and checks its version and checksum before signing. A separate runner checks the Developer ID certificate, attached Apple ticket and Gatekeeper. The workflow checks a fresh app launch and offline replay before publication, then downloads the public ZIP and compares it with the checksum of the verified archive. [Distribution setup](../macos-distribution.md)

| Check | Evidence |
| --- | --- |
| Development preview | The 0.22.0 ZIP, companion study and checksum matched the approved build byte for byte. An unauthenticated download of that ZIP opened in an empty runner account and replayed USD 14 unpaid with zero solver residual. [Public download and launch](https://github.com/bnelabs/beacon-rust/actions/runs/46601057434) |
| Distribution refusal | The same archive passed its checksum and was refused by the Developer ID check before any app launch. [Expected signature refusal](https://github.com/bnelabs/beacon-rust/actions/runs/46601057649) |
| Signing with empty configuration | The `macos-distribution` environment is limited to `main`. With its credential fields empty, the workflow selected the tested build and reported the seven missing settings. It created no signing artifact and skipped verification and publication. [Credential preflight](https://github.com/bnelabs/beacon-rust/actions/runs/46601057429) |

**Release decision.** Retain development-preview distribution. A distribution pass requires an organization Developer ID Application identity, an authorized Apple team key, an accepted ticket and the independent launch checks. The release review also needs a real browser download and first open on a clean Mac. GitHub’s hosted test assesses Gatekeeper on one marked extraction and checks the app workflow on a separate extraction of the same ZIP. [Apple’s distribution tests](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution)

## 0.23.0 preview

The full hosted suite passed on the commit tagged `v0.23.0`. A fresh arm64 extraction on the M1 Air checked the FDIC archive offline and reproduced the September 2019 funding report with networking denied. After publication, an independent runner downloaded the public ZIP without authentication, confirmed its SHA-256 and arm64 architecture, opened it through macOS Launch Services and replayed the offline clearing check. The ZIP checksum is `1078168adeda44e885c281709a8b7bc0f14348a665155db783d473934a5dd637`. [Apple Silicon build](https://github.com/bnelabs/beacon-rust/actions/runs/46608062632) · [Public download and launch](https://github.com/bnelabs/beacon-rust/actions/runs/46609393235) · [Release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.23.0)

**Release decision.** The archive passed for development-preview distribution. Organization Apple signing credentials are still required for a notarized release. [Distribution setup](../macos-distribution.md)

## 0.24.0 preview

The release added four dated US repo feeds. The Apple Silicon suite passed on the tagged source, and the OFR source review checked all 8,342 observations. A fresh M1 Air extraction verified the two longer-term histories and transferred their backup through the deployed WebAssembly engine. The independent public-download check matched the archive checksum, opened BEACON in a fresh macOS account, and replayed clearing offline. The archive SHA-256 is `bc5c497d8fa609b4f8b2b22dd63c82fbe97ae77b72fe7c68c06605415424c6da`. [OFR source and portability review](ofr-repo.md) · [Public download and launch](https://github.com/bnelabs/beacon-rust/actions/runs/46615189257) · [Release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.24.0)

## 0.25.0 preview

The tagged build passed the Apple Silicon suite, checks against BEACON 6.2.4 and hosted benchmarks. A fresh extraction on an M1 Air reproduced the new funding model results from the Linux CLI and the public browser. The separate public-download job verified the published zip, launched it in a fresh macOS account and replayed the offline clearing check. The archive SHA-256 is `e093031858288ef620c8d3e904fb41b056c9b4f19c8876f2aea8301d342ff0d1`. Developer ID signing and notarization remain open. [Funding model and replay](repo-funding-model.md) · [Public download and launch](https://github.com/bnelabs/beacon-rust/actions/runs/46625522398) · [Release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.25.0)

## 0.26.0 preview

The tagged revision passed the hosted suite on an arm64 macOS 26 runner. The published ZIP matched the tested archive. A separate hosted Mac downloaded it without authentication, opened it in an empty workspace account, and checked offline clearing and replay. The archive SHA-256 is `6849db74de7b792c02dad176c05f5b829c48910f1b752bd76625471d7fa015d9`. On the M1 Air the bundled CLI reproduced the public browser's portfolio case from its exported inputs. Developer ID signing and notarization remain open. [Public launch check](https://github.com/bnelabs/beacon-rust/actions/runs/46630770278) · [Exact scenario checks](scenario-depth.md#scenario-tools-and-saved-inputs) · [Release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.26.0)

**Release decision.** The preview passed. Developer ID distribution still needs the organization’s signing credentials. [Distribution setup](../macos-distribution.md)

## 0.27.0 preview

Save a scenario input file to the ordinary Jobs list. It keeps the selected file’s inputs and settings at submission. Cancel or retry an attempt and open a completed calculation in its scenario view. The same job format works for all seven scenario methods. The desktop CLI can submit a case with `beacon job submit-scenario`, process it with `beacon job work`, and replay it with `beacon job result`. A portable workspace includes its jobs and their verified results.

The tagged Apple Silicon build verified a European Banking Authority case at two holdings thresholds. The saved 25% result survived replacement and deletion of the source file. The 100% case survived cancellation, retry and restore. A separately tested running calculation stopped after cancellation and after its parent was forcibly closed. The original clearing job and backup checksum survived restore from the 0.20.0 bundle. [Hosted Apple Silicon suite and worker checks](https://github.com/bnelabs/beacon-rust/actions/runs/46638725905)

On an M1 Air with networking denied, the Mac bundle and WebAssembly engine moved a completed EBA job between them in both directions. Each reopened the other platform’s backup and reproduced the original report. Both engines also reproduced the four official funding shock checks. [Funding check protocol and results](funding-shock.md)

The iPhone WebKit check queued the 100% EBA case while offline, canceled it, retried, restarted the page and reopened the completed report. The WebAssembly tests checked that a late result cannot overwrite a canceled attempt and that a full 64-bit seed survives the browser’s job format. [Browser tests and deployment](https://github.com/bnelabs/beacon-rust/actions/runs/46642117007)

**Release decision.** The preview passed. The independent Apple Silicon runner downloaded the public archive, matched the SHA-256, opened the app in a clean account and verified offline clearing. The public ZIP checksum is `6c850250b14c93513a8d2d3bc6ffbeda1a5a4d6227cdd540049ace6f167d1db6`. Developer ID signing and notarization still need the organization’s credentials. [Public download and launch](https://github.com/bnelabs/beacon-rust/actions/runs/46641557703) · [0.27.0 release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.27.0)

## 0.28.0 preview

The hosted Apple Silicon run passed the Rust suite, benchmarks, workspace upgrade and pinned BEACON 6.2.4 comparisons on the tagged revision. The M1 Air reopened the 0.27.0 SOFR workspace, verified a repeat refresh and a failed refresh, and checked all three historical views through the command line and local assistant. After an offline transfer to WebAssembly and back, the same views matched. The published Mac and browser builds also reproduced the September 2019 funding shock from its original inputs. [Apple Silicon build](https://github.com/bnelabs/beacon-rust/actions/runs/46648024974) · [Provider checks review](monitoring.md#provider-checks-at-a-historical-cutoff) · [Funding model review](funding-isolation-forest.md#training-and-coverage-in-0280)

**Release decision.** The development preview passed. An independent Apple Silicon runner downloaded the ZIP without authentication, matched its SHA-256, opened it in a fresh macOS account and replayed offline clearing. The ZIP checksum is `7e81c7725d2fc955dc5e633ce85f92fb515de35258e3754252b05a7d3462aa0d`. Developer ID signing and notarization still need the organization’s credentials. [Public download and launch](https://github.com/bnelabs/beacon-rust/actions/runs/46649929573) · [0.28.0 release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.28.0)

## 0.29.0 preview

The fresh arm64 bundle trained from verified New York Fed batches during a simulated ECB outage. Its offline command line and assistant retained the originally requested markets and the subset it used. The same bundle also replayed a 0.28.0 browser export from official data with 1,787 US forest scores and 1,222 sessions in the repo balance comparison. [Funding collection review](liquidity-stress.md#recover-a-collection) · [Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46654738346)

The deployed browser engine reproduced the arm64 report offline. The iPhone-profile browser exported a partial report, and the published Mac bundle reproduced its 187 scores, requested markets, fitted market and input checksum. [Browser workflow and deployment](https://github.com/bnelabs/beacon-rust/actions/runs/46659777039)

**Mac release decision.** The development preview passed. The public archive matched the hosted build and opened in a fresh macOS account before the offline clearing check. The ZIP checksum is `c7d22a6fa40d60b5b864e91c26b1ece489c50cf2e523ecbe55301d76824fc206`. The notarized release still depends on the organization's credentials. [Public download check](https://github.com/bnelabs/beacon-rust/actions/runs/46657740598) · [0.29.0 download](https://github.com/bnelabs/beacon-rust/releases/tag/v0.29.0)
