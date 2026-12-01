# European banks’ government exposures, June 2025

This portable input contains reported sovereign exposures from the European Banking Authority’s 2025 EU-wide Transparency Exercise. It covers twelve selected banking groups and twelve issuer countries for 30 June 2025. The EBA published the figures on 4 December 2025. The amounts are millions of euros. [Exercise and data downloads](https://www.eba.europa.eu/risk-and-data-analysis/risk-analysis/eu-wide-transparency-exercise) · [Publication date and scope](https://www.eba.europa.eu/publications-and-media/press-releases/strong-capital-and-profitability-eueea-banks-context-increased-geopolitical-uncertainty-and)

The extract uses item `2520810` from the sovereign exposures file, which reports gross carrying amounts of direct, on-balance-sheet, non-derivative assets. It takes the published totals across accounting portfolios and maturities. Each column is an issuer-country group. The public file supplies seven fewer positions than the selected grid requires. Blank positions remain blank in the input. The example excludes institutions with an unreported position and records their names alongside the result. [Original sovereign exposures CSV](https://www.eba.europa.eu/assets/TE2025/Full_database/883401/tr_sov.csv) · [EBA reuse terms](https://www.eba.europa.eu/find-out-about-us/legal-notice)

By default BEACON adds the French positions of institutions whose French holdings account for at least 25% of the included holdings in their own portfolios. The denominator covers only the countries in the study. These figures describe holdings at the disclosure date. A scenario that estimates sales or price changes needs separate assumptions and inputs.

Choose **Scenarios → Portfolio overlap** to run the case entirely offline on the Mac or in the browser. Change the group and minimum share to repeat the holder check. Open the source and coverage details to see the included institutions and the checksum of the original file.

```sh
beacon scenario portfolio-overlap --input portfolio-case.json --csv pairs.csv > report.json
beacon scenario replay-portfolio-overlap report.json
beacon scenario prepare-eba-portfolios tr_sov.csv --output rebuilt-case.json
```

The original CSV has SHA-256 `33e85cba051fac4d42c76272fb00b830cf26d9cab26398db32cc100135a0956c`. [Independent extraction and calculation check](https://github.com/bnelabs/beacon-rust/actions/runs/46561498393)

The JSON retains the reported positions, explicit gaps, calculation settings and results for replay. The CSV lists every institution pair.
