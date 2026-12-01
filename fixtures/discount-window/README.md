# Frozen Fed borrowing study inputs

These files reproduce the [weekly borrowing study](../../docs/reviews/discount-window-outlook.md). They preserve the published aggregate values, their dates, the first retrieval time of each saved page and the corresponding page fingerprints. The original publications are available from the Board of Governors. [H.8 archive](https://www.federalreserve.gov/releases/h8/) · [H.4.1 archive](https://www.federalreserve.gov/releases/h41/) · [Federal Reserve reuse terms](https://www.federalreserve.gov/disclaimer.htm)

| File | File SHA-256 |
| --- | --- |
| [Bank balances through the release of 27 November 2026](h8-through-2026-11-27.json) | `cecff4ccc45826720125c0e60726e0c67b211e22f0301d4d1d737b1ebf8ded94` |
| [Primary credit through 25 November 2026](h41-through-2026-11-25.json) | `abd2d2861443162471ad939492717f005adfcf60879fc48feee5b0f351399308` |
| [2 December 2026 forecast as issued on 1 December](forecast-2026-12-02.json) | `1f1ae5dba3baaf8bded2b1978e32e3631f5d78f930eb22a70cdca380504dc846` |

The JSON archive fingerprints inside the receipt cover the normalized release records. The file checksums above also cover their formatting. The historical forecast report from the hosted Linux run had file SHA-256 `066aace30dc13916b45cdf2f926037ad16a7061b467995b5d42600c555cca9f1`. [Pipeline, calendar exceptions and independent check](https://github.com/bnelabs/beacon-rust/actions/runs/46596670150)
