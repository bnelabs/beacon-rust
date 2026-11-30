# Network estimation process review

The original estimated network uses liabilities as row totals and assets as column totals, excluding self-links. It fits a maximum-entropy matrix, compares a greedy sparse completion and propagates sampled structures into clearing percentiles. Its test cases cover scope mismatch, orientation, nonnegative entries, seeded draws and the effects of endowment loss. [Pinned reference](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/modules/risk/network_estimation.py) · [Reference tests](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/tests/test_network_estimation.py)

| Process | Review and implementation |
| --- | --- |
| Balance the declared population | The original clamps negative amounts and proportionally scales totals that disagree. The Rust workflow rejects invalid amounts, requires a balancing policy and records the original totals, factors and per-institution targets. |
| Fit the maximum-entropy network | Retain alternating row and column scaling. The original prunes small cells after stalling near structural boundaries. The Rust fit uses the no-self-link capacity constraint to identify the exact forced zero support at a tight boundary. Individual claims plus obligations above total capacity are flagged as infeasible. |
| Produce a sparse case | The original allocation can leave a claim unmatched when the only remaining creditor is the debtor. Check the remaining capacities before each allocation so a feasible problem can settle. The selected method concentrates claims through large transfers. |
| Declare endowments and shocks | Keep the obligation ratio and fractional shocks, and accept explicitly declared external assets. Derived endowments use the reconciled obligation targets and are fixed for every completion. |
| Sample and clear | Use seeded gamma weights on the maximum-entropy support and refit each draw to the balanced targets. A common Dirichlet normalization factor cancels in the first row scaling. Reconciliation and clearing residuals accompany each draw. |
| Publish bands and lineage | Report percentile bands when every requested draw has balanced and reached a clearing equilibrium. The original can include unsettled solves in the bands. Output marks every bilateral link as estimated even when its aggregates are reported. |

With assets of USD 60, 30 and 10 and obligations of USD 40, 35 and 25, A's claims and obligations consume the full USD 100. All four nonzero links are incident to A. With stated endowments equal to obligations and C's endowment removed, C alone defaults with USD 15 of shortfall. This supplies a shared case for both methods and the original implementation. The broader four-institution case checks that the reported bands respond to the chosen completion and seed.

The draw engine uses versioned ChaCha8 and gamma sampling. Point matrices are compared against the pinned estimator. The sample checks use reconciliation, seed reproducibility, clearing and ordered percentiles. [Rust sampling API](https://docs.rs/rand_distr/0.6.0/rand_distr/struct.Gamma.html)
