# Offline dataset and result format v1

Select a UTF-8 JSON manifest with an `observations.csv` and `exposures.csv` in the same folder. Each CSV has all of its documented headers. A header-only CSV is valid when the other file contains data. Imports validate the whole batch before persisting it. The input limits are 1 MiB for the manifest and 16 MiB per CSV.

## Manifest and series identity

The [three-bank manifest](../fixtures/three-bank/manifest.json) is a complete example. The manifest declares `schema_version` (1), a stable `dataset_id`, a `title`, and `data_kind` (`synthetic`, `reported`, or `estimated`). Every entry in `series` declares `provider`, the full `series_key`, `unit`, `cadence`, `source`, and `terms`. The pair of provider and series key identifies a series within the dataset. Units include `percent`, `percentage_points`, `basis_points`, `ratio`, `index`, `count`, `contracts`, and the supported network currencies.

A dataset has one network with its own `provider`, `network_key`, `source`, `terms`, complete `institutions` roster, and `unit` in whole currency units. Supported currencies are USD, EUR, GBP, JPY, CHF, TRY, CAD and AUD. The required `orientation` is `debtor_to_creditor`. Each liability is the amount its debtor owes its creditor.

Identifiers are case sensitive and begin with an ASCII letter or digit. Later characters may include letters, digits and `._-:/@+`. Use a new dataset ID when changing the manifest's meaning or roster.

## CSV records

| File | Columns |
| --- | --- |
| `observations.csv` | `provider,series_key,period,revision,published_at,unit,value` |
| `exposures.csv` | `kind,period,revision,published_at,unit,debtor,creditor,institution,amount` |

- Headers may be reordered. Fields are trimmed. `period` is a UTC date in `YYYY-MM-DD` form, and `published_at` is an RFC 3339 timestamp with offset. A blank publication field means the time is unknown. An observation value may be blank to record that it is unavailable.
- A revision is a positive integer. Increase it when revising a series period or network period. Conflicting content or publication times for an existing key are rejected. Repeat imports preserve the original first-seen and certification timestamps and source hashes.
- Observations must use the declared series unit. `daily` and `irregular` accept any date. `monthly` and `quarterly` require the appropriate period-end date. `annual` uses December 31. The v1 policy checks these declared semantics, numeric validity and key consistency. Provider calendars, completeness targets and freshness policies are future work.
- An `endowment` row sets `institution` and leaves `debtor` and `creditor` blank. A `liability` row sets `debtor` and `creditor` and leaves `institution` blank. Each network edition is a complete snapshot with one endowment for each declared institution, including explicit zeros. It uses a single publication timestamp and unit across its rows. Amounts are finite and nonnegative. Self-liabilities and repeated debtor–creditor pairs are rejected. Unlisted edges have zero liability for the purposes of clearing.

## As-of and certification

A date cutoff includes the entire UTC day. A timestamp cutoff includes the given instant. Eligible data has a period on or before the cutoff's UTC date, local first-seen time on or before the cutoff, and provider publication on or before the cutoff when supplied. Local receipt and certification are recorded as separate timestamps. The cutoff tests knowledge of the data, so a visible record can show a later certification time.

Within each visible series period select the highest eligible revision, including a revision with a blank value. For clearing choose the newest eligible network period and then its highest eligible revision. The certificate names policy `beacon-csv-v1`, the latest certification time among selected records, and a SHA-256 input digest. The digest covers the canonical JSON of the selected vintage, including cutoff and provenance. Per-record provenance includes SHA-256 of the original manifest and both CSVs. Keep those files to check the source hashes.

## Clearing and replay

The single-layer Eisenberg–Noe solver starts at full nominal payment. Each institution receives its pro rata share of its debtors' payments, adds its external endowment and pays up to its total nominal liabilities. The app and CLI can replace one named institution's endowment with a declared nonnegative amount. Selected observations are part of the input certificate. The clearing equation uses the network and the declared scenario.

The solver measures the maximum absolute fixed-point residual and reports convergence, the iteration count, and each institution's payment, shortfall, creditor loss and default status. For each institution, tolerance is the larger of `1e-10` currency units and `8 × f64::EPSILON × nominal liabilities`. The same tolerance defines default and checks the fixed-point residual. The cap is 10,000 iterations. A result that reaches the cap outside tolerance carries `converged: false`.

A successful export publishes `result.json` and `result.csv` together in a new folder. JSON embeds the certified inputs, exact solver settings and results. The scenario digest binds the certificate policy, input digest, assumptions and solver settings. The `replay` command recomputes the certificate and result with no database or source files. CSV lists one row per institution with the same cutoff, provenance, assumptions, solver version, convergence and payment fields for analysis.

## Hand calculation

The three fictional institutions use USD. A owes B 10. C owes A 10 and B 5. B has no obligations. The first edition gives A 1, B 0 and C 6 in endowments.

| Institution | Owes | Pays | Shortfall | Default |
| --- | ---: | ---: | ---: | --- |
| A | 10 | 5 | 5 | Yes |
| B | 0 | 0 | 0 | No |
| C | 15 | 6 | 9 | Yes |

C pays 6, allocating 4 to A and 2 to B. A adds its endowment of 1 and pays B 5. Total shortfall is 14 and the residual is zero. In the revised edition C has 12, A receives 8 and pays 9, and total shortfall is 4. The provider publication date of the second edition is 5 January. Its simulated first-seen date is 8 January.

Hosted CI compares both editions and an endowment override against the [pinned 6.2.4 kernel](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/modules/risk/clearing.py). The Rust suite also checks the mutually indebted ring from the [pinned clearing tests](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/tests/test_clearing.py).
