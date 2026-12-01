# U.S. bank failure evidence

The FDIC records when a bank ceased operating as a privately held institution and gives its headquarters. BEACON maps those recorded events and preserves the exact edition received by each workspace. This gives the forecast review dated outcomes at institution level. A closure can reflect several kinds of risk. The archive records the event date and location. [FDIC closure list](https://www.fdic.gov/bank-failures/failed-bank-list) · [BankFind definitions](https://banks.data.fdic.gov/bankfind-suite/failures/help)

BEACON 6.2.4 used BankFind’s separate quarterly financials endpoint for a chosen bank and field, including assets and several profitability measures. The Rust catalogue already certifies one domestic deposit series from that endpoint. Broader selection of financial fields and institutions remains in the source review. [Original FDIC adapter](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/plugins/fdic_plugin.py) · [Source catalogue](source-catalogue.md)

## Reconcile the two sources

- Read one full public BankFind response scoped to `RESTYPE:FAILURE`. Check the reported row count, query fields, source record IDs, dates, and units. Keep the historical records before October 2000 by BankFind record ID. Treat the historical fund value `0` as unavailable. [BankFind API](https://api.fdic.gov/banks/docs/) · [Failure field definitions](https://api.fdic.gov/banks/docs/failure_properties.yaml)
- Use the official closure CSV for October 2000 onward. Match BankFind by FDIC certificate and resolution fund, and require the sources to agree on date and state. Keep closure-list records whose financial details have yet to reach BankFind. A response with duplicate keys or disagreeing sources leaves the saved edition available. The CSV can contain Windows-1252 punctuation even when the server labels it UTF-8. [Official closure CSV](https://www.fdic.gov/bank-failures/download-data.csv)
- Keep nulls. BankFind reports the last assets and deposits from before the closure and an estimate of the resolution loss. BEACON converts its thousands of dollars to whole dollars. A negative loss estimate can follow from expected recoveries exceeding payouts. The checked response contained nine negative loss estimates and 485 historical records without a certificate. [FDIC BankFind amount definitions](https://api.fdic.gov/banks/docs/failure_properties.yaml)
- Each changed edition preserves its two source SHA-256 values, normalized content checksum, BankFind index date and local receipt. Reopening an earlier edition uses the local receipt. The effective closure date stays available as an event date. An identical refresh keeps the original receipt. The workspace backup includes the recorded changes and reopens earlier editions after restore.

## Verified source coverage

The 1 December 2026 hosted check reconciled each of 3,527 closures with the original files. BankFind supplied 3,524 entries. The official list supplied 579 from October 2000 onward, with 576 exact certificate and fund matches to BankFind. Three more recent records were present only in the closure list. The earliest and latest effective dates were 19 April 1934 and 27 November 2026. The events span 53 U.S. jurisdictions. [Hosted source check and receipt](https://github.com/bnelabs/beacon-rust/actions/runs/46604531435)

| Effective date | FDIC certificate | Resolution fund | BankFind amounts |
| --- | ---: | ---: | --- |
| 21 August 2026 | 33802 | 10554 | Unavailable |
| 25 September 2026 | 58590 | 10555 | Unavailable |
| 27 November 2026 | 29566 | 10556 | Unavailable |

Both original responses matched the direct Rust refresh checksums. An independent verifier compared every converted amount, date and state with the downloaded sources. The repeat import retained the receipt, a cutoff before receipt returned an empty result, and a duplicate record was refused. A restored workspace produced an identical earlier view. California in 2023 returned two events and the CSV agreed with the selected JSON. The Silicon Valley Bank record preserved 10 March 2023 and USD 209.026 billion in last reported assets. [Repeat, restore and independent verification](https://github.com/bnelabs/beacon-rust/actions/runs/46604531435)

A fresh hosted arm64 bundle repeated the file import, historical query and restore on the M1 Air with networking denied. The local assistant read the authorized workspace in pages, reproduced the report checksum and refused refresh in read-only mode. [Hosted Apple Silicon tests and bundle](https://github.com/bnelabs/beacon-rust/actions/runs/46605564189)

## Use in a forecast review

The archive supplies closure outcomes and their recorded dates. Training also needs dated financial snapshots for banks that stayed open. The FFIEC says it regenerates quarterly bulk files to include amendments. An old report date alone cannot establish which edition was available before an outcome. Preserve original publication or collection evidence for any predictor before fitting a bank-level forecast. The loss estimate and resolution outcome describe what happened after the event. [FFIEC publication and amendment schedule](https://www.cdr.ffiec.gov/Public/HelpFiles/WelcomeAdditionalInfo.htm)
