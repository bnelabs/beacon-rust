//! Shared scenario dispatch, replay and calculation receipts.

use std::collections::BTreeMap;
use std::{fmt::Write as _, io};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    Result, calibration, estimation, fire_sale, funding, invalid, layered, portfolio, regulatory,
};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Priority,
    ForcedSales,
    Funding,
    Regulatory,
    EstimatedLinks,
    PriceFit,
    PortfolioOverlap,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub schema_version: u32,
    pub method: Method,
    pub input: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_fit: Option<Box<calibration::Report>>,
}

impl Case {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.schema_version != 1 {
            return Err(invalid("Use schema version 1 for the scenario case file."));
        }
        if !self.input.is_object()
            || self
                .settings
                .as_ref()
                .is_some_and(|settings| !settings.is_object())
        {
            return Err(invalid(
                "Scenario inputs and settings must be JSON objects.",
            ));
        }
        if self.saved_fit.is_some() && self.method != Method::ForcedSales {
            return Err(invalid("A saved fit applies to forced sales."));
        }
        if self.settings.is_some() && self.method == Method::PriceFit {
            return Err(invalid(
                "Price fitting takes its settings from the sales input.",
            ));
        }
        Ok(())
    }

    pub fn run(self) -> Result<Report> {
        self.validate()?;
        self.method
            .run(Some(self.input), self.settings, self.saved_fit)
    }
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum Report {
    Priority(Box<layered::LayeredRun>),
    ForcedSales(Box<fire_sale::Run>),
    Funding(Box<funding::Run>),
    Regulatory(Box<regulatory::Run>),
    EstimatedLinks(Box<estimation::Run>),
    PriceFit(Box<calibration::Report>),
    PortfolioOverlap(Box<portfolio::Report>),
}

impl Method {
    pub fn label(self) -> &'static str {
        match self {
            Self::Priority => "Payment priority",
            Self::ForcedSales => "Forced sales",
            Self::Funding => "Funding and margin",
            Self::Regulatory => "Balance sheet stress",
            Self::EstimatedLinks => "Estimated exposures",
            Self::PriceFit => "Price impact fit",
            Self::PortfolioOverlap => "Portfolio overlap",
        }
    }

    pub fn template(self) -> Result<Value> {
        Ok(match self {
            Self::Priority => {
                json!({"input": layered::LayeredInput::example()?, "settings": layered::Settings::default()})
            }
            Self::ForcedSales => {
                json!({"input": fire_sale::Inputs::example()?, "settings": fire_sale::Settings::default()})
            }
            Self::Funding => {
                json!({"input": funding::Inputs::example()?, "settings": funding::Settings::default()})
            }
            Self::Regulatory => {
                json!({"input": regulatory::Inputs::example()?, "settings": layered::Settings::default()})
            }
            Self::EstimatedLinks => {
                json!({"input": estimation::Inputs::example()?, "settings": estimation::Settings::default()})
            }
            Self::PriceFit => json!({"input": calibration::Input::example()?, "settings": null}),
            Self::PortfolioOverlap => json!({"input": portfolio::eba::sample()?, "settings": null}),
        })
    }

    pub fn run(
        self,
        input: Option<Value>,
        settings: Option<Value>,
        saved_fit: Option<Box<calibration::Report>>,
    ) -> Result<Report> {
        if saved_fit.is_some() && self != Self::ForcedSales {
            return Err(invalid("A saved fit applies to forced sales."));
        }
        Ok(match self {
            Self::Priority => Report::Priority(Box::new(layered::LayeredRun::new(
                chosen_input(input, layered::LayeredInput::example)?,
                chosen_settings(settings)?,
            )?)),
            Self::ForcedSales => {
                let mut input = chosen_input(input, fire_sale::Inputs::example)?;
                if let Some(fit) = saved_fit {
                    fit.apply(&mut input)?;
                }
                Report::ForcedSales(Box::new(fire_sale::Run::new(
                    input,
                    chosen_settings(settings)?,
                )?))
            }
            Self::Funding => Report::Funding(Box::new(funding::Run::new(
                chosen_input(input, funding::Inputs::example)?,
                chosen_settings(settings)?,
            )?)),
            Self::Regulatory => Report::Regulatory(Box::new(regulatory::Run::new(
                chosen_input(input, regulatory::Inputs::example)?,
                chosen_settings(settings)?,
            )?)),
            Self::EstimatedLinks => Report::EstimatedLinks(Box::new(estimation::Run::new(
                chosen_input(input, estimation::Inputs::example)?,
                chosen_settings(settings)?,
            )?)),
            Self::PriceFit => {
                if settings.is_some() {
                    return Err(invalid(
                        "Price fitting takes its settings from the sales input.",
                    ));
                }
                Report::PriceFit(Box::new(calibration::Report::new(chosen_input(
                    input,
                    calibration::Input::example,
                )?)?))
            }
            Self::PortfolioOverlap => {
                let mut case = chosen_input(input, portfolio::eba::sample)?;
                if let Some(settings) = settings {
                    case.settings = serde_json::from_value(settings)?;
                }
                Report::PortfolioOverlap(Box::new(portfolio::Report::run(case)?))
            }
        })
    }

    pub fn replay(self, report: Value) -> Result<Report> {
        Ok(match self {
            Self::Priority => Report::Priority(Box::new(
                serde_json::from_value::<layered::LayeredRun>(report)?.replay()?,
            )),
            Self::ForcedSales => Report::ForcedSales(Box::new(
                serde_json::from_value::<fire_sale::Run>(report)?.replay()?,
            )),
            Self::Funding => Report::Funding(Box::new(
                serde_json::from_value::<funding::Run>(report)?.replay()?,
            )),
            Self::Regulatory => Report::Regulatory(Box::new(
                serde_json::from_value::<regulatory::Run>(report)?.replay()?,
            )),
            Self::EstimatedLinks => Report::EstimatedLinks(Box::new(
                serde_json::from_value::<estimation::Run>(report)?.replay()?,
            )),
            Self::PriceFit => Report::PriceFit(Box::new(
                serde_json::from_value::<calibration::Report>(report)?.replay()?,
            )),
            Self::PortfolioOverlap => Report::PortfolioOverlap(Box::new(
                serde_json::from_value::<portfolio::Report>(report)?.replay()?,
            )),
        })
    }
}

impl Report {
    pub fn case(&self) -> Result<Case> {
        let (method, input, settings) = match self {
            Self::Priority(run) => (
                Method::Priority,
                serde_json::to_value(&run.inputs)?,
                Some(serde_json::to_value(&run.settings)?),
            ),
            Self::ForcedSales(run) => (
                Method::ForcedSales,
                serde_json::to_value(&run.inputs)?,
                Some(serde_json::to_value(&run.settings)?),
            ),
            Self::Funding(run) => (
                Method::Funding,
                serde_json::to_value(&run.inputs)?,
                Some(serde_json::to_value(&run.settings)?),
            ),
            Self::Regulatory(run) => (
                Method::Regulatory,
                serde_json::to_value(&run.inputs)?,
                Some(serde_json::to_value(&run.settings)?),
            ),
            Self::EstimatedLinks(run) => (
                Method::EstimatedLinks,
                serde_json::to_value(&run.inputs)?,
                Some(serde_json::to_value(&run.settings)?),
            ),
            Self::PriceFit(run) => (Method::PriceFit, serde_json::to_value(&run.input)?, None),
            Self::PortfolioOverlap(run) => (
                Method::PortfolioOverlap,
                serde_json::to_value(&run.case)?,
                None,
            ),
        };
        Ok(Case {
            schema_version: 1,
            method,
            input,
            settings,
            saved_fit: None,
        })
    }

    pub fn summary(&self) -> Result<Value> {
        let mut summary = match self {
            Self::Priority(run) => scenario_receipt(
                Method::Priority,
                &run.solver_version,
                &run.input_digest,
                &run.scenario_digest,
                json!({
                    "currency": run.inputs.unit, "known_by": run.inputs.as_of,
                    "data_kind": run.inputs.data_kind, "source": run.inputs.source,
                    "total_owed": run.result.total_nominal, "total_paid": run.result.total_paid,
                    "unpaid": run.result.total_shortfall, "converged": run.result.converged,
                    "residual": run.result.residual_max_abs,
                }),
            ),
            Self::ForcedSales(run) => {
                let leg = |case: &fire_sale::Equilibrium| {
                    json!({
                        "outcome": case.outcome, "rounds": case.rounds.len(),
                        "payments": payments(case.terminal.as_ref().map(|terminal| &terminal.clearing)),
                    })
                };
                scenario_receipt(
                    Method::ForcedSales,
                    &run.solver_version,
                    &run.input_digest,
                    &run.scenario_digest,
                    json!({
                        "currency": run.inputs.network.unit, "known_by": run.inputs.network.as_of,
                        "data_kind": run.inputs.network.data_kind, "source": run.inputs.network.source,
                        "with_price_changes": leg(&run.coupled), "without_price_changes": leg(&run.zero_impact),
                        "feedback": run.feedback.as_ref().map(|effect| json!({
                            "added_shortfall": effect.added_shortfall, "added_capital_loss": effect.added_capital_loss,
                            "additional_defaults": effect.additional_defaults.len(),
                        })),
                    }),
                )
            }
            Self::Funding(run) => {
                let mut outcomes = BTreeMap::new();
                for holder in &run.holders {
                    let name = match holder.with_margin_feedback.outcome {
                        funding::Outcome::Equilibrium => "equilibrium",
                        funding::Outcome::CapitalExhausted => "capital_exhausted",
                        funding::Outcome::NonPositivePrice => "non_positive_price",
                        funding::Outcome::IterationLimit => "iteration_limit",
                    };
                    *outcomes.entry(name).or_insert(0_usize) += 1;
                }
                let (unit, as_of, data_kind, source) = match &run.inputs.driver {
                    funding::Driver::PriceShock {
                        unit,
                        as_of,
                        data_kind,
                        source,
                        ..
                    } => (*unit, *as_of, *data_kind, source),
                    funding::Driver::ClearingShortfall { network, .. } => (
                        network.unit,
                        network.as_of,
                        network.data_kind,
                        &network.source,
                    ),
                };
                scenario_receipt(
                    Method::Funding,
                    &run.solver_version,
                    &run.input_digest,
                    &run.scenario_digest,
                    json!({
                        "currency": unit, "known_by": as_of, "data_kind": data_kind, "source": source,
                        "positions": run.holders.len(), "margin_feedback_outcomes": outcomes,
                        "settlement": payments(run.clearing.as_ref()),
                    }),
                )
            }
            Self::Regulatory(run) => {
                let report = |side: fn(&regulatory::InstitutionResult) -> &regulatory::Ratios,
                              status| {
                    let mut lcr = 0;
                    let mut nsfr = 0;
                    let mut leverage = 0;
                    for row in &run.results {
                        let ratios = side(row);
                        lcr += usize::from(ratios.lcr.status == status);
                        nsfr += usize::from(ratios.nsfr.status == status);
                        leverage += usize::from(ratios.leverage.status == status);
                    }
                    json!({"lcr": lcr, "nsfr": nsfr, "leverage": leverage})
                };
                scenario_receipt(
                    Method::Regulatory,
                    &run.solver_version,
                    &run.input_digest,
                    &run.scenario_digest,
                    json!({
                        "currency": run.inputs.unit, "known_by": run.inputs.as_of,
                        "data_kind": run.inputs.data_kind, "source": run.inputs.source,
                        "rule_edition": run.inputs.rule_edition, "rule": run.inputs.rule_edition.label(),
                        "institutions": run.results.len(),
                        "below_threshold_before": report(|row| &row.before, regulatory::Threshold::BelowThreshold),
                        "below_threshold_after": report(|row| &row.after, regulatory::Threshold::BelowThreshold),
                        "unavailable_before": report(|row| &row.before, regulatory::Threshold::Unavailable),
                        "unavailable_after": report(|row| &row.after, regulatory::Threshold::Unavailable),
                    }),
                )
            }
            Self::EstimatedLinks(run) => {
                let estimate = |case: &estimation::Estimate| {
                    json!({
                        "status": case.status, "links": case.liabilities.len(), "payments": payments(case.clearing.as_ref()),
                    })
                };
                scenario_receipt(
                    Method::EstimatedLinks,
                    &run.solver_version,
                    &run.input_digest,
                    &run.scenario_digest,
                    json!({
                        "currency": run.inputs.unit, "known_by": run.inputs.as_of,
                        "data_kind": run.network_kind, "source": run.inputs.source,
                        "maximum_entropy": estimate(&run.maximum_entropy), "sparse": estimate(&run.sparse),
                        "draws": run.draws.len(), "range": run.structural_bands,
                    }),
                )
            }
            Self::PriceFit(run) => {
                let verification = match run.check_for_scenario() {
                    Ok(()) => json!({"usable": true}),
                    Err(error) => json!({"usable": false, "reason": error.to_string()}),
                };
                json!({
                    "method": run.method, "checksum": run.input_sha256,
                    "input_checksum": run.input_sha256, "currency": run.input.currency,
                    "data_kind": run.input.data_kind, "fit_through": run.input.fit_through,
                    "evaluate_through": run.input.evaluate_through, "fit_events": run.fit_events,
                    "later_events": run.check_events, "robust": run.robust_fit,
                    "ordinary": run.least_squares, "no_impact": run.no_impact, "verification": verification,
                })
            }
            Self::PortfolioOverlap(run) => {
                let input = &run.case.input;
                json!({
                    "method": run.recipe, "input_checksum": run.input_sha256, "observed_on": input.observed_on,
                    "currency": input.currency, "scale": input.scale, "quality": run.quality, "system": run.system,
                    "focus": run.unwind, "source": input.source,
                })
            }
        };
        summary["report_sha256"] = json!(report_sha256(self)?);
        Ok(summary)
    }
}

fn chosen_input<T: DeserializeOwned>(
    input: Option<Value>,
    sample: impl FnOnce() -> Result<T>,
) -> Result<T> {
    match input {
        Some(input) => Ok(serde_json::from_value(input)?),
        None => sample(),
    }
}

fn chosen_settings<T: DeserializeOwned + Default>(value: Option<Value>) -> Result<T> {
    Ok(value
        .map(serde_json::from_value)
        .transpose()?
        .unwrap_or_default())
}

fn scenario_receipt(
    method: Method,
    solver: &str,
    input: &str,
    scenario: &str,
    mut details: Value,
) -> Value {
    details["method"] = json!(method);
    details["solver"] = json!(solver);
    details["input_checksum"] = json!(input);
    details["result_checksum"] = json!(scenario);
    details
}

fn payments(result: Option<&layered::ResultSummary>) -> Option<Value> {
    result.map(|row| json!({
        "total_owed": row.total_nominal, "total_paid": row.total_paid,
        "unpaid": row.total_shortfall, "converged": row.converged, "residual": row.residual_max_abs,
    }))
}

fn report_sha256(report: &Report) -> Result<String> {
    struct HashWriter(Sha256);

    impl io::Write for HashWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let mut writer = HashWriter(Sha256::new());
    serde_json::to_writer(&mut writer, report)?;
    let mut hash = String::with_capacity(64);
    for byte in writer.0.finalize() {
        write!(hash, "{byte:02x}").expect("writing to a String cannot fail");
    }
    Ok(hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_inputs_reproduce_the_report() {
        for method in [
            Method::Priority,
            Method::ForcedSales,
            Method::Funding,
            Method::Regulatory,
            Method::EstimatedLinks,
            Method::PriceFit,
            Method::PortfolioOverlap,
        ] {
            let original = method.run(None, None, None).unwrap();
            let input_file = serde_json::to_vec(&original.case().unwrap()).unwrap();
            let reopened: Case = serde_json::from_slice(&input_file).unwrap();
            assert_eq!(
                reopened.run().unwrap().summary().unwrap(),
                original.summary().unwrap()
            );
        }
    }
}
