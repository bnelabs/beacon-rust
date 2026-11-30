# March 2023 cross-border banking study

BEACON uses 90 publicly reported claims between commercial banking systems to show how delayed outside funding can affect what other systems receive. The source is the Bank for International Settlements (BIS), Consolidated Banking Statistics, dataflow `WS_CBS_PUB` 1.0. The data period ends on March 31, 2023, a quarter that included the failure of Silicon Valley Bank and the takeover of Credit Suisse. This is a sensitivity study on quarter-end data. Its cash balances, payment timing and outcomes are hypothetical. [BIS data and definitions](https://data.bis.org/topics/CBS) · [Federal Reserve review](https://www.federalreserve.gov/publications/2023-April-SVB-Supervision-and-Regulation.htm) · [FINMA announcement](https://www.finma.ch/en/news/2023/03/20230319-mm-cs-ubs/)

## Try it

Open **Guide → Open March 2023 study**. Run **Baseline**, then **France funding freeze**. The baseline pays USD 1.539 trillion across the modelled links. When outside cash for France is set to zero, the same claims leave about USD 154.72 billion unpaid across eight banking systems, including about USD 16.92 billion outside France. These are unpaid balances under the stated assumptions. The units represent groups of banks, and the result gives no estimate of which individual banks might fail.

```sh
beacon study --output baseline
beacon study --funding-freeze --output freeze
beacon replay freeze/result.json
```

The CSVs can also be imported into a new workspace with `beacon import manifest.json`. Select the supplied `manifest.json` in the app. BEACON records a new local receipt at import. The embedded study uses the pinned sample receipt, so the two receipts and their result checksums can differ even though the payments agree.

## Source, checks and assumptions

- **Scope.** Austria (AT), Australia (AU), Belgium (BE), Germany (DE), Spain (ES), France (FR), the United Kingdom (GB), Ireland (IE), Japan (JP) and the United States (US). The sample selects a group with a positive public claim for each of the 90 ordered, non-domestic pairs. It omits other economies, domestic claims and non-bank sectors. Completeness refers only to these ten systems.
- **Claims.** Use consolidated total claims on banks, all currencies expressed in US dollar equivalents, all instruments and maturities, on a guarantor basis. The series attributes claims to the country of the party ultimately bearing repayment risk after recognized risk transfers. The reporting country is the creditor. The counterparty country is the debtor in this study. The amounts may include positions across multiple currencies and maturities.
- **Preparation.** `bis-claims.csv` retains the selected source rows. Require the full series identity, public disclosure status, quarter and unit on every row. Convert millions to whole US dollars and check every ordered pair appears once. `observations.csv` records the sum of the 90 claims in US dollar billions.
- **Outside funds.** Treat the reported positions as simultaneously payable at equal priority. For each system, assume outside cash equals any excess of amounts owed over incoming payments, plus a buffer of 2% of gross amounts owed. This rule gives a fully funded comparison before the shock. France has the largest initial gap. The freeze removes all of its assumed outside cash, leaving the original claims and other starting balances intact.
- **Availability.** The original publication time for the exact revised rows is unknown. BEACON pins the source snapshot observed on November 30, 2026. A cutoff before that receipt yields no observations or network.

[Direct BIS CSV query](https://stats.bis.org/api/v2/data/dataflow/BIS/WS_CBS_PUB/1.0/Q.S..4R.U.C.A.A.TO1.B.?startPeriod=2023-Q1&endPeriod=2023-Q1) · [BIS permitted use](https://data.bis.org/help/legal)

The selected source rows have SHA-256 `ef48313f1b82dd3e06f2b226a2a2bf2e3e1611f353cda67af0261ed92fe03501`. BIS supplies these statistics without warranty. The study does not imply BIS endorsement or provide an investment recommendation.
