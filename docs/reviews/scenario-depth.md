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

The first implementation covers the layered scenario declaration, solver, desktop results and JSON replay. The wider scenario-depth review remains open.

## Layered clearing verification

Reviewed revision `307915c` on 30 November 2026. **The layered slice passed.** The signed bundle passed 17 Rust tests and compared each priority tier, total shortfall, and default cause with BEACON 6.2.4. The replay matched exactly and the cap test reported nonconvergence and a USD 2 residual. [Hosted Apple Silicon evidence](https://github.com/bnelabs/beacon-rust/actions/runs/46394103146)

The native flow opened the labeled example, reported USD 12 total shortfall, and distinguished A's insolvency from B's transmitted illiquidity. The settlement details traced A's USD 2 margin payment to C. The native file panel exported JSON, and the bundled CLI reproduced it byte for byte with network access denied. The review instance was closed and its temporary bundle and data removed.

The hosted three-layer benchmark used 200 institutions, 597 liabilities, and 31 certified scenario runs. The median was 664.625 µs and the maximum was 949.458 µs. The measured scope includes validation, clearing and result construction for the fixed fixture.

## Fire-sale port

The port compiles one layered network per scenario and reuses it across clearing rounds and the zero-impact comparison. Only the external assets change between rounds. The intermediate path records clearing and liquidation quantities without duplicating the complete edge report at every round. The terminal settlement, when present, includes the layer and liability detail.

The price-floor path records the attempted price and the sale that led to it. The rounded iteration threshold uses both price movement and realised sale proceeds. Each intermediate clearing must pass its own residual check before it can drive the next round. The hosted review compares the two-bank price, shortfall and proceeds paths with the pinned engine. The fixture also supplies a hand-calculated zero-impact comparison and replay check. [Original fire-sale tests](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/tests/test_fire_sale.py)
