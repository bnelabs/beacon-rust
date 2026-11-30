# BEACON Rust milestone reviews

The [migration plan](rust-migration-plan.md) defines the acceptance criteria. Each review records the tested revision, expected and observed results, gaps, and the decision on readiness to advance.

| Milestone | Status | Evidence required to advance |
| --- | --- | --- |
| 1. Offline slice | Verification in progress | Fresh Apple Silicon bundle, CSV import and certification, repeat import, late revision, clearing parity and JSON replay |
| 2. Monitoring | Planned | Pinned provider contracts, per-series freshness, recorded fixtures, bounded live checks and offline restart |
| 3. Scenario depth | Planned | Layered clearing and fire-sale fixtures, orientation, economic invariants, convergence and replay |
| 4. Migration and release | Planned | Legacy import comparisons, backup and restore, artifact integrity and a clean release launch |
| Forecast evidence | Follow-on review | Prespecified baselines and vintage-aware holdout results per target and series |

## Milestone 1

The hand-checkable example expects payments of USD 5, 0 and 6 for A, B and C before the revised network is available. The total shortfall is USD 14, with a zero residual. After the revision becomes visible, the shortfall is USD 4. Repeat import must preserve the original receipt and certificate. The native workflow must inspect both vintages and export a result that replays from its JSON alone.
