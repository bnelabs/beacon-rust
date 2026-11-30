use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::layered::{ClearingModel, LayeredInput, ResultSummary, Settings as ClearingSettings};
use crate::model::{validate_amount, validate_id};
use crate::{Result, digest, invalid};

const VERSION: u32 = 1;
const SOLVER: &str = "coupled-fire-sale-v1";
const MAX_BOOK_ROUNDS: usize = 4_000_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inputs {
    pub schema_version: u32,
    pub network: LayeredInput,
    pub assets: Vec<Asset>,
    pub books: Vec<InstitutionBook>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    pub id: String,
    pub initial_price: f64,
    pub price_shock: f64,
    pub price_impact: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibration: Option<Box<crate::calibration::Report>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstitutionBook {
    pub institution: String,
    pub initial_capital: f64,
    pub margin: Margin,
    pub holdings: Vec<Holding>,
    pub liquidation_order: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Margin {
    pub initial: f64,
    pub sensitivity: f64,
    pub reference_volatility: f64,
    pub lower: f64,
    pub upper: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Holding {
    pub asset: String,
    pub units: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub tolerance: f64,
    pub max_rounds: u32,
    pub stability_limit: Option<f64>,
    pub clearing: ClearingSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            tolerance: 1e-10,
            max_rounds: 1_000,
            stability_limit: None,
            clearing: ClearingSettings::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub schema_version: u32,
    pub solver_version: String,
    pub input_digest: String,
    pub scenario_digest: String,
    pub inputs: Inputs,
    pub settings: Settings,
    pub coupled: Equilibrium,
    pub zero_impact: Equilibrium,
    pub feedback: Option<Feedback>,
}

impl Run {
    pub fn new(mut inputs: Inputs, settings: Settings) -> Result<Self> {
        settings.clearing.validate()?;
        if !settings.tolerance.is_finite()
            || !(0.0..1.0).contains(&settings.tolerance)
            || settings.tolerance == 0.0
            || !(1..=1_000).contains(&settings.max_rounds)
        {
            return Err(invalid(
                "Fire-sale settings require a tolerance between zero and one and a 1–1,000 round cap.",
            ));
        }
        if settings
            .stability_limit
            .is_some_and(|limit| !limit.is_finite() || limit <= 0.0)
        {
            return Err(invalid(
                "An explicit stability limit must be finite and positive.",
            ));
        }
        inputs.normalize(settings.max_rounds)?;
        let mut network = ClearingModel::new(&inputs.network)?;
        let model = SaleModel::new(&inputs, &network)?;
        let coupled = model.evolve(&mut network, &settings, true)?;
        let zero_impact = model.evolve(&mut network, &settings, false)?;
        let feedback = coupled
            .terminal
            .as_ref()
            .zip(zero_impact.terminal.as_ref())
            .map(|(total, baseline)| Feedback {
                added_shortfall: total.clearing.total_shortfall - baseline.clearing.total_shortfall,
                added_capital_loss: baseline
                    .capital
                    .iter()
                    .zip(&total.capital)
                    .map(|(before, after)| before - after)
                    .sum(),
                additional_defaults: total
                    .clearing
                    .institutions
                    .iter()
                    .zip(&baseline.clearing.institutions)
                    .filter(|(total, baseline)| {
                        total.default_cause.is_some() && baseline.default_cause.is_none()
                    })
                    .map(|(total, _)| total.institution.clone())
                    .collect(),
            });
        if feedback
            .as_ref()
            .is_some_and(|value| !value.added_capital_loss.is_finite())
        {
            return Err(invalid("Aggregate capital loss exceeds the numeric range."));
        }
        let input_digest = digest(&inputs)?;
        let scenario_digest = digest(&(SOLVER, &input_digest, &settings))?;
        Ok(Self {
            schema_version: VERSION,
            solver_version: SOLVER.into(),
            input_digest,
            scenario_digest,
            inputs,
            settings,
            coupled,
            zero_impact,
            feedback,
        })
    }

    pub fn replay(self) -> Result<Self> {
        if self.schema_version != VERSION || self.solver_version != SOLVER {
            return Err(invalid(
                "Unsupported fire-sale result schema or solver version.",
            ));
        }
        let recomputed = Self::new(self.inputs.clone(), self.settings.clone())?;
        if self != recomputed {
            return Err(invalid(
                "The fire-sale replay differs from the exported inputs or result.",
            ));
        }
        Ok(recomputed)
    }
}

impl Inputs {
    pub fn example() -> Result<Self> {
        Ok(serde_json::from_slice(include_bytes!(
            "../../../fixtures/fire-sale/scenario.json"
        ))?)
    }

    fn normalize(&mut self, max_rounds: u32) -> Result<()> {
        if self.schema_version != VERSION || self.assets.is_empty() {
            return Err(invalid(
                "Declare at least one asset and the supported fire-sale schema version.",
            ));
        }
        self.network.normalize()?;
        if self.books.len() != self.network.endowments.len() {
            return Err(invalid("Declare one balance sheet per institution."));
        }
        let size = self
            .assets
            .len()
            .checked_mul(self.books.len())
            .and_then(|size| size.checked_mul(max_rounds as usize));
        if size.is_none_or(|size| size > MAX_BOOK_ROUNDS) {
            return Err(invalid(
                "The scenario's round evidence exceeds four million institution-asset slots.",
            ));
        }
        self.assets.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        let mut assets = BTreeSet::new();
        for asset in &self.assets {
            validate_id("Asset ID", &asset.id)?;
            if !assets.insert(asset.id.as_str()) {
                return Err(invalid(format!("Duplicate asset {}.", asset.id)));
            }
            validate_amount("Price impact", asset.price_impact)?;
            if let Some(fit) = &asset.calibration {
                fit.verify_for(
                    &asset.id,
                    self.network.unit,
                    self.network.data_kind,
                    asset.price_impact,
                )?;
            }
            positive_price(asset.initial_price)?;
            positive_price(asset.initial_price + asset.price_shock)?;
        }
        self.books
            .sort_unstable_by(|a, b| a.institution.cmp(&b.institution));
        for (book, endowment) in self.books.iter_mut().zip(&self.network.endowments) {
            if book.institution != endowment.institution || book.holdings.len() != self.assets.len()
            {
                return Err(invalid(
                    "Balance sheet and holdings must match the declared institutions and assets.",
                ));
            }
            validate_amount("Initial capital", book.initial_capital)?;
            book.margin.validate()?;
            book.holdings.sort_unstable_by(|a, b| a.asset.cmp(&b.asset));
            for (holding, asset) in book.holdings.iter().zip(&self.assets) {
                if holding.asset != asset.id {
                    return Err(invalid(
                        "Declare one holding for each asset in every balance sheet.",
                    ));
                }
                validate_amount("Units held", holding.units)?;
            }
            if let Some(order) = &book.liquidation_order
                && (order.len() != assets.len()
                    || order.iter().map(String::as_str).collect::<BTreeSet<_>>() != assets)
            {
                return Err(invalid("A liquidation order must list every asset once."));
            }
        }
        Ok(())
    }
}

impl Margin {
    pub(crate) fn validate(&self) -> Result<()> {
        validate_amount("Margin sensitivity", self.sensitivity)?;
        validate_amount("Reference volatility", self.reference_volatility)?;
        if !(0.0 < self.lower
            && self.lower <= self.initial
            && self.initial <= self.upper
            && self.upper <= 1.0)
        {
            return Err(invalid(
                "The initial margin and its bounds must be ordered within (0, 1].",
            ));
        }
        Ok(())
    }

    pub(crate) fn after_mark(&self, mark: f64, initial_value: f64) -> Result<f64> {
        let scale = if initial_value > 0.0 {
            initial_value
        } else {
            1.0
        };
        let volatility = mark.abs() / scale;
        if !volatility.is_finite() {
            return Err(invalid(
                "The mark exceeds the margin model's numeric range.",
            ));
        }
        Ok(
            (self.initial + self.sensitivity * (volatility - self.reference_volatility))
                .clamp(self.lower, self.upper),
        )
    }
}

fn positive_price(price: f64) -> Result<()> {
    if !(price.is_finite() && price > 0.0) {
        return Err(invalid(
            "Initial and shocked prices must be finite and positive.",
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "status", deny_unknown_fields)]
pub enum Outcome {
    Converged,
    RoundLimit,
    PriceFloor { asset: String, round: u32 },
    UnsettledClearing { round: u32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Equilibrium {
    pub outcome: Outcome,
    pub rounds: Vec<Round>,
    pub terminal: Option<Terminal>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Round {
    pub number: u32,
    pub prices: Vec<f64>,
    pub next_prices: Vec<f64>,
    pub capital: Vec<f64>,
    pub margins: Vec<f64>,
    pub paid: Vec<f64>,
    pub shortfall: Vec<f64>,
    pub demand: Vec<f64>,
    pub sold_units: Vec<Vec<f64>>,
    pub proceeds: Vec<f64>,
    pub unmet_demand: Vec<f64>,
    pub holdings_after: Vec<Vec<f64>>,
    pub cash_raised: Vec<f64>,
    pub price_residual: f64,
    pub liquidation_residual: f64,
    pub stability_headroom: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Terminal {
    pub prices: Vec<f64>,
    pub holdings: Vec<Vec<f64>>,
    pub cash_raised: Vec<f64>,
    pub capital: Vec<f64>,
    pub clearing: ResultSummary,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feedback {
    pub added_shortfall: f64,
    pub added_capital_loss: f64,
    pub additional_defaults: Vec<String>,
}

struct SaleModel<'a> {
    inputs: &'a Inputs,
    original_holdings: Vec<Vec<f64>>,
    base_prices: Vec<f64>,
    shocked_prices: Vec<f64>,
    initial_values: Vec<f64>,
    order: Vec<Option<Vec<usize>>>,
    price_scale: f64,
    cash_scale: f64,
}

impl<'a> SaleModel<'a> {
    fn new(inputs: &'a Inputs, network: &ClearingModel) -> Result<Self> {
        let base_prices: Vec<_> = inputs
            .assets
            .iter()
            .map(|asset| asset.initial_price)
            .collect();
        let shocked_prices = inputs
            .assets
            .iter()
            .map(|asset| asset.initial_price + asset.price_shock)
            .collect();
        let original_holdings: Vec<Vec<_>> = inputs
            .books
            .iter()
            .map(|book| book.holdings.iter().map(|row| row.units).collect())
            .collect();
        let initial_values: Vec<_> = original_holdings
            .iter()
            .map(|row| value(row, &base_prices))
            .collect();
        if initial_values
            .iter()
            .zip(&inputs.books)
            .any(|(size, book)| {
                !size.is_finite() || size * book.margin.initial - book.initial_capital > 1e-10
            })
        {
            return Err(invalid(
                "Every initial portfolio must be finite and financeable at its declared initial margin.",
            ));
        }
        let cash_scale = inputs
            .network
            .endowments
            .iter()
            .zip(&initial_values)
            .zip(network.nominal_by_institution())
            .map(|((cash, marked), liabilities)| cash.amount + marked + liabilities)
            .fold(1.0, f64::max);
        if !cash_scale.is_finite() {
            return Err(invalid(
                "Initial balance-sheet totals exceed the numeric range.",
            ));
        }
        let order = inputs
            .books
            .iter()
            .map(|book| {
                book.liquidation_order.as_ref().map(|ids| {
                    ids.iter()
                        .map(|id| {
                            inputs
                                .assets
                                .binary_search_by(|asset| asset.id.cmp(id))
                                .expect("validated liquidation order")
                        })
                        .collect()
                })
            })
            .collect();
        let price_scale = base_prices.iter().copied().fold(1e-12, f64::max);
        Ok(Self {
            inputs,
            original_holdings,
            base_prices,
            shocked_prices,
            initial_values,
            order,
            price_scale,
            cash_scale,
        })
    }

    fn evolve(
        &self,
        network: &mut ClearingModel,
        settings: &Settings,
        impact: bool,
    ) -> Result<Equilibrium> {
        let mut prices = self.shocked_prices.clone();
        let mut holdings = self.original_holdings.clone();
        let mut cash = vec![0.0; self.inputs.books.len()];
        let mut sold_total = vec![0.0; prices.len()];
        let mut rounds = Vec::new();
        for number in 1..=settings.max_rounds {
            let (capital, margins) = self.marks(&prices)?;
            let headroom = self.headroom(
                &prices,
                &holdings,
                &margins,
                settings.stability_limit,
                impact,
            )?;
            self.apply_external_assets(network, &holdings, &cash, &prices)?;
            let clearing = network.clear(&self.inputs.network, &settings.clearing, false);
            if !clearing.converged {
                return Ok(Equilibrium {
                    outcome: Outcome::UnsettledClearing { round: number },
                    rounds,
                    terminal: None,
                });
            }
            let shortfall: Vec<_> = clearing
                .institutions
                .iter()
                .map(|row| row.shortfall)
                .collect();
            let mut demand = Vec::new();
            let mut sold_units = Vec::new();
            let mut proceeds = Vec::new();
            for (i, held) in holdings.iter_mut().enumerate() {
                let portfolio = value(held, &prices);
                let needed = (portfolio - capital[i].max(0.0) / margins[i]).max(shortfall[i]);
                let sale = sell(held, &prices, needed, portfolio, self.order[i].as_deref());
                let realised = value(&sale, &prices);
                for ((held, total), sold) in held.iter_mut().zip(&mut sold_total).zip(&sale) {
                    *held -= sold;
                    *total += sold;
                }
                cash[i] += realised;
                demand.push(needed);
                proceeds.push(realised);
                sold_units.push(sale);
            }
            let next_prices: Vec<_> = self
                .inputs
                .assets
                .iter()
                .zip(&self.shocked_prices)
                .zip(&sold_total)
                .map(|((asset, base), sold)| {
                    if impact {
                        base - asset.price_impact * sold
                    } else {
                        *base
                    }
                })
                .collect();
            if next_prices.iter().any(|price| !price.is_finite())
                || cash.iter().any(|amount| !amount.is_finite())
            {
                return Err(invalid("The fire-sale path exceeds the numeric range."));
            }
            let price_residual = prices
                .iter()
                .zip(&next_prices)
                .map(|(old, new)| (old - new).abs())
                .fold(0.0, f64::max)
                / self.price_scale;
            let liquidation_residual =
                proceeds.iter().copied().fold(0.0, f64::max) / self.cash_scale;
            let unmet_demand = demand
                .iter()
                .zip(&proceeds)
                .map(|(needed, realised)| (needed - realised).max(0.0))
                .collect();
            let paid = clearing.institutions.iter().map(|row| row.paid).collect();
            rounds.push(Round {
                number,
                prices,
                next_prices: next_prices.clone(),
                capital,
                margins,
                paid,
                shortfall,
                demand,
                sold_units,
                proceeds,
                unmet_demand,
                holdings_after: holdings.clone(),
                cash_raised: cash.clone(),
                price_residual,
                liquidation_residual,
                stability_headroom: headroom,
            });
            if let Some(asset) = next_prices.iter().position(|price| *price <= 0.0) {
                let outcome = Outcome::PriceFloor {
                    asset: self.inputs.assets[asset].id.clone(),
                    round: number,
                };
                return Ok(Equilibrium {
                    outcome,
                    rounds,
                    terminal: None,
                });
            }
            prices = next_prices;
            if price_residual.max(liquidation_residual) <= settings.tolerance {
                self.apply_external_assets(network, &holdings, &cash, &prices)?;
                let clearing = network.clear(&self.inputs.network, &settings.clearing, true);
                if !clearing.converged {
                    return Ok(Equilibrium {
                        outcome: Outcome::UnsettledClearing { round: number },
                        rounds,
                        terminal: None,
                    });
                }
                let (capital, _) = self.marks(&prices)?;
                let terminal = Terminal {
                    prices,
                    holdings,
                    cash_raised: cash,
                    capital,
                    clearing,
                };
                return Ok(Equilibrium {
                    outcome: Outcome::Converged,
                    rounds,
                    terminal: Some(terminal),
                });
            }
        }
        Ok(Equilibrium {
            outcome: Outcome::RoundLimit,
            rounds,
            terminal: None,
        })
    }

    fn marks(&self, prices: &[f64]) -> Result<(Vec<f64>, Vec<f64>)> {
        let changes: Vec<_> = prices
            .iter()
            .zip(&self.base_prices)
            .map(|(current, base)| current - base)
            .collect();
        let mut capital = Vec::new();
        let mut margins = Vec::new();
        for ((book, initial), original) in self
            .inputs
            .books
            .iter()
            .zip(&self.initial_values)
            .zip(&self.original_holdings)
        {
            let mark = value(original, &changes);
            let net = book.initial_capital + mark;
            if !net.is_finite() {
                return Err(invalid("Marked capital exceeds the numeric range."));
            }
            capital.push(net);
            margins.push(book.margin.after_mark(mark, *initial)?);
        }
        Ok((capital, margins))
    }

    fn apply_external_assets(
        &self,
        network: &mut ClearingModel,
        holdings: &[Vec<f64>],
        cash: &[f64],
        prices: &[f64],
    ) -> Result<()> {
        let assets: Vec<_> = self
            .inputs
            .network
            .endowments
            .iter()
            .zip(holdings)
            .zip(cash)
            .map(|((initial, holdings), raised)| initial.amount + raised + value(holdings, prices))
            .collect();
        network.set_external_assets(&assets)
    }

    fn headroom(
        &self,
        prices: &[f64],
        holdings: &[Vec<f64>],
        margins: &[f64],
        explicit_limit: Option<f64>,
        impact: bool,
    ) -> Result<f64> {
        let mut remaining: f64 = 1.0;
        if impact {
            for (i, row) in holdings.iter().enumerate() {
                let margin = margins[i];
                for (asset, (&quantity, &price)) in row.iter().zip(prices).enumerate() {
                    let slope = self.inputs.assets[asset].price_impact;
                    if quantity == 0.0
                        || slope == 0.0
                        || (margin == 1.0 && explicit_limit.is_none())
                    {
                        continue;
                    }
                    let utilised = explicit_limit.map_or_else(
                        || slope * quantity * (1.0 - margin) / (margin * price),
                        |limit| slope / limit,
                    );
                    let headroom = 1.0 - utilised;
                    if !headroom.is_finite() {
                        return Err(invalid("Stability diagnostics exceed the numeric range."));
                    }
                    remaining = remaining.min(headroom);
                }
            }
        }
        Ok(remaining)
    }
}

fn value(units: &[f64], prices: &[f64]) -> f64 {
    units
        .iter()
        .zip(prices)
        .map(|(units, price)| units * price)
        .sum()
}

fn sell(
    holdings: &[f64],
    prices: &[f64],
    demand: f64,
    value: f64,
    order: Option<&[usize]>,
) -> Vec<f64> {
    if let Some(order) = order {
        let mut sold = vec![0.0; holdings.len()];
        let mut remaining = demand;
        for &asset in order {
            let amount = remaining.min(holdings[asset] * prices[asset]);
            sold[asset] = (amount / prices[asset]).min(holdings[asset]);
            remaining -= amount;
        }
        sold
    } else {
        let fraction = if value > 0.0 {
            (demand / value).min(1.0)
        } else {
            0.0
        };
        holdings.iter().map(|held| held * fraction).collect()
    }
}
