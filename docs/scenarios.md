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

## Funding spiral

Choose **Funding spiral** under **Scenarios**. The example first clears USD 100 owed by Bank A to Bank B. Bank A can pay USD 50. Raising USD 50 at the initial USD 10 asset price would take five units. At USD 0.01 per unit sold, that implies an initial USD 0.05 decline. The model then computes how much of the declared one-unit position can still be financed after capital is marked and the margin requirement changes. Bank B has no shortfall and no price shock in its own model.

The JSON input specifies either a `price_shock` with its source, timestamp, currency, signed price change and one holder, or a `clearing_shortfall` with a layered network and declared funding positions. A funding position names its institution and asset and uses the scenario currency for price per unit, equity and impact per unit sold. It also declares units and the margin parameters. Every defaulting institution in a clearing-driven scenario requires a position. Optional positions at other institutions show their zero-shortfall outcome. Each position is solved independently. The shortfall translation uses the declared initial price as a first-order estimate and describes sales separate from the modeled holder's subsequent deleveraging.

Results show equilibrium or a termination reason, the last price and capital, retained units, and the residual in both units and price. The report compares constant and responsive margins and gives an amplification decomposition when both settle. The impact limit describes the linearized, constant-margin, small-shock case. Larger shocks can exhaust capital even below that limit. Use the coupled fire-sale model for a shared market with endogenous sales across portfolios. [Synthetic funding input](../fixtures/funding-spiral/scenario.json) · [Pinned liquidity spiral](https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/modules/risk/liquidity_spiral.py)

```sh
beacon scenario funding-spiral
beacon scenario funding-spiral --input fixtures/funding-spiral/scenario.json > result.json
beacon scenario replay-funding-spiral result.json
```

## Balance sheet stress

Choose **Balance sheet stress** under **Scenarios**. The example traces Bank B's unpaid USD 100 to Bank A as a creditor loss. A 10% decline on Bank A's declared USD 100 price-sensitive book adds USD 10. Its liquidity coverage falls from 150% to 40%, and its leverage ratio falls from 10% to zero. Net stable funding remains above its modeled threshold. The result shows the two loss channels, any losses beyond the modeled liquid assets, and the numerator and denominator of each ratio.

Declare balance sheets in one currency at one as-of timestamp. Include the layered network at the same timestamp to apply creditor losses, a price decline to apply a separate mark, or both. Set the rule edition explicitly. The covered Basel edition uses declared eligible balances and requires confirmation that no short-term secured transaction needs to be unwound for the HQLA caps. The 6.2.4 historical edition preserves the original factor treatment for comparison. The JSON export includes both the selected edition and the calculation evidence. [Synthetic balance sheets](../fixtures/regulatory/scenario.json) · [Rule scope and process review](reviews/regulatory.md)

```sh
beacon scenario balance-sheet
beacon scenario balance-sheet --input fixtures/regulatory/scenario.json > result.json
beacon scenario replay-balance-sheet result.json
```

## Network estimation

Choose **Network estimation** under **Scenarios** to compare two possible networks from the same aggregate claims and obligations. Each estimated link names its debtor and creditor. The first section shows how the two completions differ in link count, shortfall and marginal residual. The next section reports shortfall and default counts across seeded structural draws. The percentiles measure sensitivity to unknown bilateral links under the declared totals, endowments and shock.

Supply explicit totals per institution in one currency. Use `require_matching_totals` to catch a population mismatch or `scale_to_smaller` to opt into proportional rescaling. The report includes both original totals, both factors and the matched targets. Set the endowment basis to `explicit` with an `external_endowment` for each institution, or `ratio_of_obligations` with a declared `ratio`. The optional `endowment_loss_fraction` runs from zero to one and is applied to the same endowment for every completion.

The default uses 64 draws, seed 42 and concentration 1. The CLI supports 1–512 draws and up to 1,000 institutions. Higher concentration keeps sampled links closer to the maximum-entropy allocation. Each draw reconciles to the declared targets before clearing. A failed fit or unsettled clearing leaves the bands unavailable and records the residual. The result includes the exact settings and the seeded computations for replay from JSON. [Synthetic aggregate inputs](../fixtures/network-estimation/scenario.json) · [Network estimation process review](reviews/network-estimation.md)

```sh
beacon scenario estimate-network
beacon scenario estimate-network --input fixtures/network-estimation/scenario.json --seed 17 > result.json
beacon scenario replay-estimate-network result.json
```

### Exposure map

Open **Exposure map** alongside the exposure table in **Clearing** or **Network estimation**. The two bundled examples include labeled synthetic locations. **Country focus** narrows the arcs to links touching institutions in that country. Stroke width follows nominal size. Arrows point from the debtor to the creditor. The table retains all rows.

Use **Open location file** for another network. The JSON contains `schema_version` 1, `applies_to`, an RFC 3339 `available_at`, `source`, and `institutions`. Each row gives `institution`, a three-letter `country` code, and `latitude` and `longitude` in decimal degrees. Use the dataset ID for a certified network and the result's input digest for an estimate. Availability is a declared time for this separate annotation. Files are loaded in the current app session. [Location example](../fixtures/three-bank/locations.json)

## Compare overlapping portfolios

In **Portfolio overlap**, run the June 2025 European Banking Authority case or open a portfolio JSON. Each row gives signed positions for one institution, in one currency and scale. Position labels must match the columns. Enter zero for a reported zero and `null` where the amount is unavailable. Choose how to handle gaps in the input settings. The default for a file with omitted settings requires complete data.

The result shows which institutions put similar proportions into the same positions (signed cosine similarity), what fraction of positions they share and what fraction they share in the same direction. A shared holdings score rises when each position is held more evenly across the institutions. The concentration details for each group show how much it is dominated by a few holders. Choose a position group and minimum portfolio share to total the positions that meet the rule. The saved report records the original amounts, omissions, settings and result. The pair CSV includes the three comparisons for each pair. [Public study and preparation instructions](../examples/eba-june-2025/)
