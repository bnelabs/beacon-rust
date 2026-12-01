# Portfolio overlap and concentration review

The original BEACON compared the positions that institutions hold in common, distinguished long and short positions, measured concentration, and let the user select a position and minimum portfolio share. BEACON Rust restores those calculations. The result can show an overlap score even when two portfolios are very different in size. The selected group amount is a holdings total under a rule. Sale volumes and estimated price changes require the separate forced-sale calculation. [Original BEACON kernel](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/modules/engine/portfolio_overlap.py)

## Compare against the published source

The study uses the EBA disclosure for 30 June 2025, published on 4 December 2025. An independent reader compared every selected numeric value and missing position with the original sovereign CSV. It found 137 disclosed rows and seven absent positions in the twelve-by-twelve selection. The study retains six complete institutions and twelve issuer-country groups. It lists the excluded institutions and preserves the missing cells in the original input. [Study scope and instructions](../../examples/eba-june-2025/) · [Original release](https://www.eba.europa.eu/risk-and-data-analysis/risk-analysis/eu-wide-transparency-exercise)

| Result | June 2025 case |
| --- | ---: |
| Gross positions among the retained institutions | €785.86 billion |
| Shared holdings score after accounting for the number of institutions | 45.77% |
| Institution pairs | 15 |
| French positions held by institutions meeting the 25% cutoff | €61.30 billion |
| Share of included French positions held by those institutions | 40.79% |

Société Générale was the one institution above the French cutoff. French exposures accounted for 44.75% of its gross holdings across the twelve selected groups. The result describes the selected reported positions and depends on which groups enter the calculation.

## Check the calculation and replay

The hosted comparison used the pinned original kernel. It checked all three metrics for every pair, concentration and effective holder counts for every group, overall concentration, and the amount, institutions and shares at the selected cutoff. The hosted Rust tests checked long and short positions, explicit exclusions, reported zeroes, a hand-calculated pair, and rejection of a changed report. The CLI recreated the saved JSON byte for byte. [Official source and original kernel comparison](https://github.com/bnelabs/beacon-rust/actions/runs/46561498393)

The original report uses square matrices. The Rust report lists each pair once, with identifiers, the complete input and the comparison settings. Both directions have the same pair values. All pairs can be exported as CSV.

## Browser verification

The hosted iPhone WebKit check opened the EBA input from Data sources, ran the analysis, changed the threshold, and downloaded the pair table and result. Workspaces reproduced the downloaded result. Both headline tables fit the phone viewport. The published WebAssembly module reproduced the hosted reference report, input checksum and CSV. At a 100% French cutoff the result returned zero holdings and kept the pair comparisons unchanged. [Live source catalogue](https://bnelabs.github.io/beacon-rust/#sources) · [Hosted browser tests and deployment](https://github.com/bnelabs/beacon-rust/actions/runs/46564229795)

## Mac and local assistant verification

A fresh arm64 bundle on an M1 Air opened the EBA study. The app showed one qualifying institution at the default 25% cutoff. Changing the cutoff to 100% showed zero qualifying holdings. The CLI ran with networking denied and reproduced the hosted JSON and CSV byte for byte. The published WebAssembly engine replayed that Mac report. The local assistant test opened the file explicitly selected when starting the connection and recomputed the threshold with networking denied. The hosted tests also verified that a request for a selected file without a file grant is refused. [Apple Silicon build and tests](https://github.com/bnelabs/beacon-rust/actions/runs/46564207288) · [Public release](https://github.com/bnelabs/beacon-rust/releases/tag/v0.16.0)

An independent Apple Silicon runner fetched the public archive, verified its checksum, and launched BEACON through macOS Launch Services in a clean workspace. [Public download verification](https://github.com/bnelabs/beacon-rust/actions/runs/46565777708)

**Decision.** The common-holdings workflow meets the scenario parity check for this dataset and ships in the development preview. The disclosure covers issuer countries and one reporting date. Security-by-security concentration and analysis across reporting dates need suitable inputs from additional sources.
