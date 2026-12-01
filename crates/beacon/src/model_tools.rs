mod funding;
mod monitoring;
mod scenario;

pub(crate) use funding::{
    CompareWeeklyLiquidity, FitLiquidity, InspectFedBorrowing, InspectLiquidity, TestFundingShock,
};
pub(crate) use scenario::{ScenarioArgs, ScenarioReplayArgs, verify_scenario};

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use beacon_core::{Assumptions, EXAMPLE_BEFORE, Run, calibration, fire_sale, parse_cutoff, study};
use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::model_inventory;
use crate::store::{Store, read_bounded};
use crate::workflow::{Selection, inspect, parse_endowment, preview};

pub(crate) use monitoring::{
    InspectBankFailures, InspectFeed, InspectGdpHistory, InspectSource, MonitoringScope,
    RefreshFeed, RefreshSource, SavedMonthlyForecast, ScheduleFeed, ThresholdFeed, list_monitoring,
};

#[derive(Clone, Default)]
pub(crate) struct Tools {
    pub workspace: Option<PathBuf>,
    pub sale_history: Option<PathBuf>,
    pub fire_sale_scenario: Option<PathBuf>,
    pub portfolio_file: Option<PathBuf>,
    pub scenario_case: Option<PathBuf>,
    pub monitoring: Option<MonitoringScope>,
    pub allow_public_funding: bool,
    pub funding_report: Option<PathBuf>,
    pub fed_borrowing_archive: Option<PathBuf>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ClearingArgs {
    /// Workspace dataset ID from list_datasets.
    pub dataset: Option<String>,
    /// Use the public March 2023 study. With no dataset or study, use the three-bank test fixture.
    pub public_study: Option<bool>,
    /// An exact UTC date or timestamp. Required for a workspace dataset.
    pub known_by: Option<String>,
    /// Optional override written as INSTITUTION=AMOUNT in the dataset's currency.
    pub endowment: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SalesArgs {
    /// Set to true to use the sale history selected when starting the connection.
    pub use_selected_files: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PortfolioArgs {
    /// Use only the portfolio file selected when starting this connection. Otherwise use the public EBA study.
    pub use_selected_file: Option<bool>,
    /// Optional instrument ID to check. Give the minimum percent as well.
    pub instrument: Option<String>,
    /// Optional share of a holder's analyzed positions, from 0 to 100 percent.
    pub minimum_percent: Option<f64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ModelArgs {
    /// Optional ID to show one card. Omit to read the model inventory.
    pub id: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ForecastStudyArgs {
    /// The supplied BEACON forecast study input object as JSON text, up to 512 KiB.
    pub input_json: String,
}

pub(crate) fn fit_forecast_study(args: ForecastStudyArgs) -> Result<Value> {
    anyhow::ensure!(
        args.input_json.len() <= 512 * 1024,
        "Provide a study input under 512 KiB."
    );
    let input = serde_json::from_str(&args.input_json)?;
    Ok(beacon_core::outlook::Report::fit(input)?.summary())
}

pub(crate) fn fit_monthly_forecast(args: ForecastStudyArgs) -> Result<Value> {
    anyhow::ensure!(
        args.input_json.len() <= 512 * 1024,
        "Provide monthly forecast inputs under 512 KiB."
    );
    let input = serde_json::from_str(&args.input_json)?;
    Ok(beacon_core::outlook::monthly::Report::fit(input)?.summary())
}

impl Tools {
    pub(crate) fn call(&self, name: &str, arguments: &str) -> Result<Value> {
        match name {
            "list_datasets" => {
                let fields: serde_json::Map<String, Value> = serde_json::from_str(arguments)?;
                anyhow::ensure!(fields.is_empty(), "Listing datasets takes no arguments.");
                self.list_datasets()
            }
            "inspect_cutoff" => self.inspect(serde_json::from_str(arguments)?),
            "run_clearing" => self.clear(serde_json::from_str(arguments)?),
            "describe_models" => describe_models(serde_json::from_str(arguments)?),
            "inspect_fed_borrowing" => self.inspect_fed_borrowing(serde_json::from_str(arguments)?),
            "fit_sale_impact" => self.fit_impact(serde_json::from_str(arguments)?),
            "run_fitted_fire_sale" => self.run_fitted_sale(serde_json::from_str(arguments)?),
            "run_portfolio_overlap" => self.portfolio(serde_json::from_str(arguments)?),
            "run_scenario" => self.run_scenario(serde_json::from_str(arguments)?),
            "verify_scenario" => verify_scenario(serde_json::from_str(arguments)?),
            "fit_forecast_study" => fit_forecast_study(serde_json::from_str(arguments)?),
            "fit_monthly_forecast" => fit_monthly_forecast(serde_json::from_str(arguments)?),
            _ => bail!("BEACON does not provide that tool."),
        }
    }

    pub(crate) fn portfolio(&self, args: PortfolioArgs) -> Result<Value> {
        use beacon_core::portfolio::{Report, UnwindRequest};
        let selected = if args.use_selected_file.unwrap_or(false) {
            Some(self.portfolio_file.as_deref().context(
                "Choose a portfolio file when starting the connection with --portfolio-file.",
            )?)
        } else {
            None
        };
        let mut case = crate::scenarios::portfolio_case(selected)?;
        match (args.instrument, args.minimum_percent) {
            (Some(instrument), Some(percent)) => {
                case.settings.unwind = Some(UnwindRequest {
                    instrument,
                    minimum_share: percent / 100.0,
                });
            }
            (None, None) => {}
            _ => bail!("Give the instrument ID and minimum percent together."),
        }
        let report = Report::run(case)?;
        let input = &report.case.input;
        let mut pairs: Vec<_> = report.pairs.iter().collect();
        pairs.sort_by(|a, b| b.signed_cosine.total_cmp(&a.signed_cosine));
        Ok(json!({
            "recipe": report.recipe, "input_sha256": report.input_sha256,
            "observed_on": input.observed_on, "source": input.source,
            "currency": input.currency, "scale": input.scale,
            "quality": report.quality, "system": report.system, "unwind": report.unwind,
            "instruments": report.instruments.iter().map(|row| json!({"id": input.instruments[row.column].id,
                "name": input.instruments[row.column].name, "gross_exposure": row.gross_exposure,
                "holders": row.holders, "effective_holders": row.effective_holders})).collect::<Vec<_>>(),
            "highest_overlap": pairs.iter().take(5).map(|pair| json!({
                "left": input.institutions[pair.left], "right": input.institutions[pair.right],
                "signed_cosine": pair.signed_cosine, "name_overlap": pair.name_overlap,
                "same_side_overlap": pair.same_side_overlap,
            })).collect::<Vec<_>>(),
        }))
    }

    pub(crate) fn list_datasets(&self) -> Result<Value> {
        let entries = self
            .workspace
            .as_ref()
            .map(|path| {
                Store::readonly_catalogue(path).context("Read the selected workspace catalogue.")
            })
            .transpose()?
            .unwrap_or_default();
        Ok(json!({
            "total": entries.len(),
            "sample_available": true,
            "public_study": {
                "id": study::ID,
                "title": "March 2023 cross-border banking study",
                "known_by": study::KNOWN_BY,
                "scope": "90 public BIS claims across ten banking systems, with assumed outside cash",
                "run_arguments": {"public_study": true},
                "funding_freeze_arguments": {"public_study": true, "endowment": "FR=0"},
            },
            "datasets": entries.into_iter().take(100).map(|(id, title)| json!({"id":id,"title":title})).collect::<Vec<_>>(),
        }))
    }

    pub(crate) fn inspect(&self, args: ClearingArgs) -> Result<Value> {
        if args.endowment.is_some() {
            bail!("An endowment override applies when running clearing.");
        }
        let snapshot = self.clearing_snapshot(&args)?;
        let public_study = args.public_study.unwrap_or(false);
        let edition = snapshot.inputs.network.as_ref();
        Ok(json!({
            "data_kind": snapshot.inputs.manifest.data_kind,
            "known_by": snapshot.inputs.as_of,
            "input_digest": snapshot.certificate.input_digest,
            "certified_at": snapshot.certificate.certified_at,
            "observation_count": snapshot.inputs.observations.len(),
            "missing_observation_count": snapshot.missing_observations(),
            "certification_policy": snapshot.certificate.policy_version,
            "network_period": edition.map(|record| record.data.period),
            "network_revision": edition.map(|record| record.data.revision),
            "network_available": edition.is_some(),
            "currency": snapshot.inputs.manifest.network.unit,
            "dataset_id": snapshot.inputs.manifest.dataset_id,
            "network_source": public_study.then_some(&snapshot.inputs.manifest.network.source),
            "network_assumptions": public_study.then_some(&snapshot.inputs.manifest.network.terms),
            "network_links": edition.map(|record| record.data.liabilities.len()),
        }))
    }

    pub(crate) fn clear(&self, args: ClearingArgs) -> Result<Value> {
        let snapshot = self.clearing_snapshot(&args)?;
        let assumptions = Assumptions {
            endowment_override: args.endowment.as_deref().map(parse_endowment).transpose()?,
        };
        let run = Run::new(snapshot.inputs, assumptions)?;
        let result = &run.result;
        Ok(json!({
            "data_kind": run.inputs.manifest.data_kind,
            "dataset_id": run.inputs.manifest.dataset_id,
            "currency": run.inputs.manifest.network.unit,
            "known_by": run.inputs.as_of,
            "input_digest": run.certificate.input_digest,
            "scenario_digest": run.scenario_digest,
            "solver": run.solver.version,
            "total_due": result.total_nominal,
            "total_paid": result.total_paid,
            "unpaid": result.total_shortfall,
            "institutions_in_default": result.institutions.iter().filter(|row| row.defaulted).count(),
            "settled": result.converged,
            "residual": result.residual_max_abs,
        }))
    }

    pub(crate) fn fit_impact(&self, args: SalesArgs) -> Result<Value> {
        let fit = self.fit(args.use_selected_files.unwrap_or(false))?;
        Ok(fit_summary(&fit))
    }

    pub(crate) fn run_fitted_sale(&self, args: SalesArgs) -> Result<Value> {
        let selected = args.use_selected_files.unwrap_or(false);
        let fit = self.fit(selected)?;
        let summary = fit_summary(&fit);
        let mut input = if selected {
            load_selected(
                self.fire_sale_scenario.as_deref(),
                "Choose a fire-sale scenario when starting the connection.",
                "Read the selected fire-sale scenario.",
            )?
        } else {
            fire_sale::Inputs::example()?
        };
        fit.apply(&mut input)?;
        let run = fire_sale::Run::new(input, fire_sale::Settings::default())?;
        Ok(json!({
            "fit": summary,
            "scenario_digest": run.scenario_digest,
            "outcome": run.coupled.outcome,
            "rounds": run.coupled.rounds.len(),
            "unpaid": run.coupled.terminal.as_ref().map(|terminal| terminal.clearing.total_shortfall),
            "unpaid_without_price_impact": run.zero_impact.terminal.as_ref().map(|terminal| terminal.clearing.total_shortfall),
        }))
    }

    fn fit(&self, selected: bool) -> Result<calibration::Report> {
        let input = if selected {
            load_selected(
                self.sale_history.as_deref(),
                "Choose a sale history when starting the connection.",
                "Read the selected sale history.",
            )?
        } else {
            calibration::Input::example()?
        };
        Ok(calibration::Report::new(input)?)
    }

    fn clearing_snapshot(&self, args: &ClearingArgs) -> Result<crate::workflow::Preview> {
        if args.public_study.unwrap_or(false) {
            anyhow::ensure!(
                args.dataset.is_none(),
                "Choose the public study or a workspace dataset."
            );
            return preview(
                Path::new(""),
                &Selection::PublicStudy,
                args.known_by.as_deref().unwrap_or(study::KNOWN_BY),
            );
        }
        match &args.dataset {
            Some(id) => {
                let path = self
                    .workspace
                    .as_deref()
                    .context("This connection has access to bundled examples.")?;
                let cutoff = args
                    .known_by
                    .as_deref()
                    .context("Enter a date or timestamp to inspect workspace data.")?;
                let inputs = Store::readonly_vintage(path, id, parse_cutoff(cutoff)?)
                    .context("Read the dataset from the selected workspace.")?;
                inspect(inputs)
            }
            None => preview(
                Path::new(""),
                &Selection::Example,
                args.known_by.as_deref().unwrap_or(EXAMPLE_BEFORE),
            ),
        }
    }
}

fn fit_summary(fit: &calibration::Report) -> Value {
    let check = fit.check_for_scenario();
    json!({
        "asset": fit.input.asset_id,
        "data_kind": fit.input.data_kind,
        "currency": fit.input.currency,
        "input_sha256": fit.input_sha256,
        "method": fit.method,
        "fit_through": fit.input.fit_through,
        "evaluate_through": fit.input.evaluate_through,
        "fitting_sales": fit.fit_events,
        "later_sales": fit.check_events,
        "records_received_after_fitting": fit.records_after_fit_receipt,
        "records_received_after_evaluation": fit.records_after_evaluation_receipt,
        "largest_fitted_sale": fit.largest_fitted_sale,
        "outlier_allowance": fit.input.noise_allowance,
        "meets_scenario_check": check.is_ok(),
        "scenario_check_failure": check.err().map(|error| error.to_string()),
        "fit_with_reduced_outlier_weight": fit.robust_fit,
        "ordinary_fit": fit.least_squares,
        "no_impact": fit.no_impact,
    })
}

pub(crate) fn describe_models(args: ModelArgs) -> Result<Value> {
    let cards = match args.id {
        Some(id) => std::slice::from_ref(model_inventory::card(&id).context("Unknown model ID.")?),
        None => model_inventory::CARDS,
    };
    Ok(json!({ "models": cards }))
}

fn load_selected<T: serde::de::DeserializeOwned>(
    path: Option<&Path>,
    choose: &str,
    read: &str,
) -> Result<T> {
    let path = path.with_context(|| choose.to_owned())?;
    let bytes = read_bounded(path, 16 * 1024 * 1024).with_context(|| read.to_owned())?;
    serde_json::from_slice(&bytes).with_context(|| read.to_owned())
}
