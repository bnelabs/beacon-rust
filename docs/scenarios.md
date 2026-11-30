# Layered clearing

Select **Scenarios** and **Run seniority example** to see how settlement changes when liabilities have priorities. **Open scenario JSON** runs a local declaration. **Export JSON** saves the reviewed inputs, solver settings, and results for replay.

The schema uses `schema_version` 1. It names the scenario, source, declared as-of time and data kind. The file declares one currency, the external endowment of each institution, and the liabilities for each named layer. Each liability identifies its debtor and creditor. Lower seniority numbers get paid first. Debts within the same priority share available resources pro rata. The declared as-of time describes the scenario's inputs. Observation and exposure vintages from the local certificate remain available under **Clearing**.

The solver starts with full nominal payments and iterates to the greatest fixed point. It checks the residual for each institution within each layer. The report gives the solver version, tolerances, convergence, payment and shortfall by institution, and settlement and loss on each liability. A default is classified by comparing available resources with the amount the institution would have if all counterparties paid in full.

The synthetic example gives A USD 6 and makes A owe USD 12 in two equally senior layers, plus USD 4 in the unsecured layer. A pays USD 4 on its USD 8 secured obligation to B and USD 2 on its USD 4 margin obligation to C. A pays zero unsecured. B receives USD 4 and pays it to C against USD 6 owed. Both A and B default. Total shortfall is USD 12.

```sh
beacon scenario layered
beacon scenario layered --input fixtures/layered-clearing/scenario.json > result.json
beacon scenario replay-layered result.json
```

The CLI also accepts `--max-iterations` from 1 to 100,000. Each loaded declaration is limited to 16 MiB and one million institution-layer pairs. [Synthetic input](../fixtures/layered-clearing/scenario.json) · [Original clearing reference](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/modules/risk/clearing.py)

## Coupled fire sale

Choose **Coupled fire sale** under **Scenarios**. The synthetic example shows how A's sales turn a USD 50 shortfall into USD 62.50. The market price moves from USD 10 to USD 7.50 to USD 5, and the zero-impact comparison isolates USD 12.50 of added shortfall.

The input embeds a layered network. Its endowments are external assets excluding the illiquid holdings. Each asset declares an initial price, absolute price shock and price impact per unit sold. Each institution declares capital, the initial margin, sensitivity, reference volatility, margin bounds, and a holding for every asset. A declared liquidation order must contain each asset once. The default sale spreads across holdings in proportion to units within each portfolio.

The report preserves prices, clearing payments and shortfalls, margin, sales and unmet demand in each round. It compares the solution with an otherwise identical zero-impact run. A nonpositive price, unsettled inner clearing, or round cap leaves a recorded path and a termination reason. The terminal summary is present when the relevant run converges. [Synthetic fire-sale input](../fixtures/fire-sale/scenario.json)

```sh
beacon scenario fire-sale
beacon scenario fire-sale --input fixtures/fire-sale/scenario.json > result.json
beacon scenario replay-fire-sale result.json
```
