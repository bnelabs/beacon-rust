# Scenario depth process review

The pinned numerical baseline is BEACON 6.2.4. Each stage below records the declared inputs, the original operator outcome, and the check that will establish parity. [Pinned risk modules](https://github.com/bnelabs/beacon/tree/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/modules/risk)

| Process | Original outcome | Rust decision and acceptance check |
| --- | --- | --- |
| Allocate available funds by seniority | The original layer solver pools receipts across layers and exhausts senior priorities first. Layers of the same rank settle pro rata. | **Retain.** The Rust fixture checks both priority and equal-rank allocation. Its result traces debtor, creditor, paid amount, and loss. Hosted verification compares each layer against the pinned kernel. |
| Verify convergence and default propagation | The original compares the change in each institution's total payment across layers. It records default rounds and distinguishes insolvency from transmitted illiquidity. | **Improve.** Retain the classification and first default iteration. Test changes and residuals for every layer and institution so that offsetting layer changes cannot hide a convergence problem. Check the iteration cap, total payments, and creditor loss conservation. |
| Close the fire-sale loop | The original re-marks holdings, solves clearing, derives sales from shortfalls and margin needs, moves prices, and repeats. It isolates feedback by rerunning the same inputs at zero price impact. | **Retain the coupled workflow.** Reuse the layered clearing engine. Match the hand-computed price, cash and shortfall paths, liquidation order, losses, and the price-floor refusal. Record feedback and baseline results separately. |
| Separate funding and price channels | The original liquidity spiral derives a price response from declared impact and margin parameters. Coupling can use a clearing shortfall as the shock input. | **Review the channel boundary.** Record the source of each shock, the stability limit and the relation to the coupled calculation. Check the zero-feedback case and avoid applying the same market impact twice. |
| Translate balance-sheet results | The original translates losses to supported LCR, NSFR and leverage categories. It reports missing denominators and refuses inconsistent clearing outputs. | **Retain stated coverage and verify factors.** Pin the applicable rule edition. Compare worked cases and refusals before presenting the ratios in scenario results. |
| Estimate an unobserved network | The original supports dense and sparse marginal completions and propagates structural uncertainty into clearing bands. | **Retain after measured-network checks.** Report marginal reconciliation, method and sample seed. Compare bounds, residuals and percentile ordering, and identify estimated inputs in the app and export. |

Layered clearing, coupled fire sales, funding, covered balance sheet stress and network estimation are implemented and replayable. Certified and estimated exposures also have native tables and geographic views.

## Layered clearing verification

Reviewed revision `307915c` on 30 November 2026. **The layered slice passed.** The signed bundle passed 17 Rust tests and compared each priority tier, total shortfall, and default cause with BEACON 6.2.4. The replay matched exactly and the cap test reported nonconvergence and a USD 2 residual. [Hosted Apple Silicon evidence](https://github.com/bnelabs/beacon-rust/actions/runs/46394103146)

The native flow opened the labeled example, reported USD 12 total shortfall, and distinguished A's insolvency from B's transmitted illiquidity. The settlement details traced A's USD 2 margin payment to C. The native file panel exported JSON, and the bundled CLI reproduced it byte for byte with network access denied. The review instance was closed and its temporary bundle and data removed.

The hosted three-layer benchmark used 200 institutions, 597 liabilities, and 31 certified scenario runs. The median was 664.625 µs and the maximum was 949.458 µs. The measured scope includes validation, clearing and result construction for the fixed fixture.

## Fire-sale port

The port compiles one layered network per scenario and reuses it across clearing rounds and the zero-impact comparison. Only the external assets change between rounds. The intermediate path records clearing and liquidation quantities without duplicating the complete edge report at every round. The terminal settlement, when present, includes the layer and liability detail.

The price-floor path records the attempted price and the sale that led to it. The convergence threshold uses both price movement and realised sale proceeds. Each intermediate clearing must pass its own residual check before it can drive the next round. [Original fire-sale tests](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/tests/test_fire_sale.py)

Reviewed revision `ed4d99c` on 30 November 2026. **The coupled fire-sale slice passed.** The hosted arm64 workflow passed formatting, Clippy and 20 Rust tests. The fresh signed bundle matched the original round prices, shortfalls and sale proceeds. The fixed 200-institution, 20-asset benchmark had a median of 0.922 ms and a maximum of 1.884 ms across 31 coupled runs that included the zero-impact comparison. [Hosted Apple Silicon evidence](https://github.com/bnelabs/beacon-rust/actions/runs/46395887990)

On the M1 Air, the native example converged in three rounds at prices of USD 10, 7.50 and 5 per unit. Combined shortfall was USD 62.50, of which USD 12.50 came from price impact. The terminal layered residual was zero. The native export replayed byte for byte with network access denied. The app was closed, and the isolated bundle, data and replay files were removed.

## Funding feedback verification

The original connects an institution's clearing shortfall to a first-order asset price change, then models a holder's further deleveraging. The Rust workflow accepts that declared channel or a direct external price change. It uses a common margin schedule with the fire-sale model and independently checks the position and price residuals. Capital exhaustion, a nonpositive price and the iteration cap are explicit outcomes. The price amplification components require two settled runs. [Pinned model](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/modules/risk/liquidity_spiral.py) · [Pinned wiring tests](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/tests/test_clearing_spiral_coupling.py)

Reviewed revision `200e0bb` on 30 November 2026. **The funding slice passed.** Hosted comparisons matched the original shortfall translation, final prices, holdings, capital, margin and amplification. The native app traced the USD 50 shortfall to a USD 0.05 decline per unit. Further deleveraging produced a USD 9.9497534685 price, 51.00% displayed margin and 1.00493× amplification, with price residual below USD 1e-15 per unit. The native JSON replayed byte for byte with network access denied. The test app was closed and its files removed. [Hosted Apple Silicon evidence](https://github.com/bnelabs/beacon-rust/actions/runs/46399424838)

## Balance sheet stress verification

The [regulatory process review](regulatory.md) records the supported historical and covered Basel rule editions, the factor corrections, the modeled stress accounting and native evidence.

## Network review and readiness

The [network estimation review](network-estimation.md) records the shared hand case, the structural draws, and the native map and export checks. The [portfolio overlap review](portfolio-overlap.md) checks the shared calculation against official exposures and the pinned original kernel. The original country risk feeds and provider-specific institution profiles are tracked in the [capability parity ledger](../capability-parity.md).

Reviewed through `a54d3e5` on 30 November 2026. **The core scenario milestone is accepted.** It has independent clearing, fire-sale, funding, balance sheet and estimation fixtures, deterministic replay, and native review of reported and estimated exposure paths. Migration and release work can begin.

## Scenario tools and saved inputs

The original scenario service ran prediction and scenario calculations through the same service. BEACON Rust connects seven calculations directly to the Mac and browser tools. Both use the declared inputs and settings. The reply carries the currency and date where applicable, the source or data type, the input checksum and a checksum of the complete report. The balance-sheet reply identifies the rule edition and counts unavailable ratios. The network-estimation reply identifies estimates as estimates. [Original scenario service](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/services/scenario_service.py)

Save the inputs for another run with the same settings. Save the full result to verify the output as well. A Mac assistant can read the prepared case selected when the connection starts. Both versions rerun the saved result before returning a verification receipt. [App and tool steps](../model-tools.md#run-and-verify-scenarios-with-an-assistant)

The 0.26.0 Apple Silicon build compared assistant receipts and replays against the CLI for all seven calculations. It refused a modified payment result and a request for an undeclared path. A test inference provider and a test Codex client called the packaged server. The browser tests verified all seven report types and reopened the saved European Banking Authority case offline in an iPhone profile. [Hosted Apple Silicon check](https://github.com/bnelabs/beacon-rust/actions/runs/46629137590) · [Hosted browser check](https://github.com/bnelabs/beacon-rust/actions/runs/46630163280)

On the M1 Air, setting the June 2025 French holdings threshold to **100%** reproduced the same report in the bundled CLI, local assistant and deployed WebAssembly with networking denied. At 25%, one institution met the rule. At 100%, none met it. The calculation included six institutions and twelve position groups and recorded seven missing positions in the source. The browser's exported inputs reopened in the Mac CLI and returned the same complete report. The report checksum at the 100% threshold was `54b423165c33b23610d4f2e95d13b7dcd3e0f7652327230d84021315b392ce43`. [June 2025 case and public source](../../examples/eba-june-2025/)

**Decision.** Accept the seven scenario calculations and case transfer for the local and browser tool workflows. Signed-in provider sessions have their own connection review. [Connection evidence](../model-tools.md#connection-reviews)
