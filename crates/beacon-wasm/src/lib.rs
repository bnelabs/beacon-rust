use anyhow::{Context, Result};
use beacon_core::forecast::training;
use beacon_core::{
    Assumptions, Batch, Dataset, EndowmentOverride, Run, Vintage, backup, bea, calibration,
    custom_source, estimation, failures, filings, fire_sale, forecast, funding, layered, liquidity,
    outlook, parse_cutoff, portfolio, primary_credit, regulatory, study,
};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
mod archive;
mod monitor;
mod published;
mod queue;
#[path = "../../beacon/src/news/rss.rs"]
mod rss;

#[path = "../../beacon/src/model_inventory.rs"]
mod model_inventory;
#[cfg(target_arch = "wasm32")]
#[path = "../../beacon/src/reports.rs"]
mod reports;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    StudyDataset,
    Study {
        cutoff: Option<String>,
        funding_freeze: bool,
    },
    Import {
        manifest: String,
        observations: String,
        exposures: String,
        previous: Option<Dataset>,
    },
    Inspect {
        dataset: Dataset,
        cutoff: String,
    },
    Clear {
        dataset: Dataset,
        cutoff: String,
        starting_cash: Option<EndowmentOverride>,
    },
    Replay {
        result: Box<Run>,
    },
    Csv {
        result: Box<Run>,
    },
    Scenario {
        kind: Scenario,
        input: Option<Value>,
        saved_fit: Option<Box<calibration::Report>>,
        settings: Option<Value>,
    },
    ScenarioTemplate {
        kind: Scenario,
    },
    BacktestForecast {
        input: Box<forecast::Input>,
    },
    ReplayForecast {
        report: Box<forecast::Report>,
    },
    OutlookStudy {
        input: Box<outlook::Input>,
    },
    OutlookSummary {
        input: Box<outlook::Input>,
    },
    ReplayOutlookStudy {
        report: Box<outlook::Report>,
    },
    MonthlyReference {
        archives: Vec<outlook::Archive>,
    },
    MonthlySaved {
        histories: Vec<custom_source::History>,
        target: String,
        months: [String; 5],
    },
    MonthlySummary {
        input: Box<outlook::monthly::Input>,
    },
    ReplayMonthlyForecast {
        report: Box<outlook::monthly::Report>,
    },
    LiquidityPlan {
        selection: liquidity::Selection,
    },
    RepoFundingPlan {
        selection: liquidity::Selection,
    },
    FitLiquidity {
        input: Box<liquidity::Input>,
    },
    ReplayLiquidity {
        report: Box<liquidity::Report>,
    },
    ExplainLiquidity {
        input: Box<liquidity::Input>,
        market: liquidity::Market,
        day: NaiveDate,
    },
    CompareWeeklyFunding {
        funding: Box<liquidity::Report>,
        borrowing: Box<primary_credit::Archive>,
    },
    ReplayWeeklyFunding {
        report: Box<liquidity::weekly::Report>,
    },
    InspectFedBorrowing {
        archive: Box<primary_credit::Archive>,
        cutoff: String,
        clock: primary_credit::Clock,
    },
    TrainingSources,
    TrainMonthly {
        input: Box<training::Input>,
        holdout_months: u32,
    },
    ReplayMonthlyFit {
        report: Box<training::Report>,
    },
    CheckPriceFit {
        report: Box<calibration::Report>,
    },
    PortfolioPairs {
        report: Box<portfolio::Report>,
    },
    ReplayScenario {
        kind: Scenario,
        report: Value,
    },
    Backup {
        state: backup::State,
    },
    VerifyBackup {
        archive: backup::Archive,
    },
    CustomSourceDefaults {
        treasury: bool,
    },
    CustomSourceAddress {
        source: Box<custom_source::Source>,
    },
    CustomSourceView {
        history: Box<custom_source::History>,
        cutoff: Option<String>,
        #[serde(default)]
        csv: bool,
    },
    CustomSourceFailure {
        history: Box<custom_source::History>,
        started_at: DateTime<Utc>,
        health: beacon_core::monitoring::Health,
    },
    Models {
        id: Option<String>,
    },
    Monitor(Box<monitor::Request>),
    Releases {
        history: Option<beacon_core::news::History>,
        cutoff: Option<String>,
    },
    Filings {
        history: Option<filings::History>,
        company: Option<String>,
        cutoff: Option<String>,
    },
    AcceptBea {
        archive: Option<Box<bea::Archive>>,
        workbook: Box<bea::Workbook>,
    },
    InspectBea {
        archive: Option<Box<bea::Archive>>,
        quarter: Option<String>,
        cutoff: Option<String>,
        clock: bea::Clock,
        csv: bool,
    },
    BankFailureSources,
    InspectBankFailures {
        history: Option<failures::History>,
        cutoff: Option<String>,
        state: Option<String>,
        from: Option<NaiveDate>,
        through: Option<NaiveDate>,
        csv: Option<bool>,
    },
    Queue(Box<queue::Command>),
    InspectLegacy {
        snapshot: Box<beacon_core::legacy::ImportedSnapshot>,
        cutoff: String,
    },
    Locations {
        document: String,
        scope: String,
        cutoff: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Scenario {
    Priority,
    ForcedSales,
    Funding,
    Regulatory,
    EstimatedLinks,
    PriceFit,
    PortfolioOverlap,
}

/// Run a named operation over explicitly supplied data. This interface does no I/O.
#[wasm_bindgen]
pub fn dispatch(request_json: &str) -> std::result::Result<String, JsValue> {
    let execute = || {
        let request = serde_json::from_str(request_json)?;
        Ok(serde_json::to_string(&run(request)?)?)
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

/// Certify file bytes using the same parser and receipt rules as the Mac importer.
#[wasm_bindgen]
pub fn import_csv(
    manifest: &[u8],
    observations: &[u8],
    exposures: &[u8],
    previous_json: &str,
) -> std::result::Result<String, JsValue> {
    let execute = || {
        let batch = Batch::parse(manifest, observations, exposures)?;
        let previous = serde_json::from_str(previous_json)?;
        Ok(serde_json::to_string(&import_batch(batch, previous)?)?)
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

/// Replays a clearing report before rendering it with the same templates as macOS.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn render_report(format: &str, report_json: &str) -> std::result::Result<Vec<u8>, JsValue> {
    let execute = || {
        let report: Run = serde_json::from_str(report_json)?;
        let verified = report.replay()?;
        match format {
            "pdf" => Ok(reports::summary_pdf(&verified)),
            "xlsx" => reports::spreadsheet(&verified),
            _ => anyhow::bail!("Choose a PDF or spreadsheet report."),
        }
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

/// Certify the exact bytes retrieved by the browser and bind them to a refresh attempt.
#[wasm_bindgen]
pub fn finish_monitor(check_json: &str, payload: &[u8]) -> std::result::Result<String, JsValue> {
    let execute = || {
        let check = serde_json::from_str(check_json)?;
        Ok(serde_json::to_string(&monitor::finish(check, payload)?)?)
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

#[wasm_bindgen]
pub fn finish_releases(
    history_json: &str,
    payload: &[u8],
    published: bool,
) -> std::result::Result<String, JsValue> {
    use beacon_core::news::{FEED_ID, History};

    let execute = || {
        let mut history: Option<History> = serde_json::from_str(history_json)?;
        let history = history.get_or_insert_with(History::default);
        let seen = Utc::now();
        let snapshot;
        let (body, hosted_retrieved_at) = if published {
            snapshot = published::Snapshot::parse(payload, FEED_ID, seen)?;
            anyhow::ensure!(
                snapshot.window.is_none()
                    && beacon_core::sha256(snapshot.payload.as_bytes()) == snapshot.sha256,
                "The published releases do not match their checksum."
            );
            (snapshot.payload.as_bytes(), Some(snapshot.retrieved_at))
        } else {
            anyhow::ensure!(
                payload.len() <= 512 * 1024,
                "Choose an RSS file under 512 KiB."
            );
            (payload, None)
        };
        let added = history.accept(rss::parse(body)?, seen)?;
        Ok(serde_json::to_string(&json!({
            "history": history, "added": added, "hosted_retrieved_at": hosted_retrieved_at,
        }))?)
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FilingImport {
    history: Option<filings::History>,
    company: Option<String>,
    older_file: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceImport {
    source: custom_source::Source,
    started_at: DateTime<Utc>,
    received_at: DateTime<Utc>,
    previous: Option<custom_source::History>,
    save: bool,
}

#[wasm_bindgen]
pub fn check_custom_source(options: &str, body: &[u8]) -> std::result::Result<String, JsValue> {
    let execute = || {
        let options: SourceImport = serde_json::from_str(options)?;
        let checked = custom_source::Checked::read(
            options.source,
            body,
            options.started_at,
            options.received_at,
        )?;
        let result = if options.save {
            let at = Utc::now().max(options.received_at);
            let (history, inserted) =
                custom_source::History::accept(options.previous, checked, at)?;
            json!({ "inserted": inserted, "view": history.as_of(at)?, "history": history })
        } else {
            serde_json::to_value(checked.preview)?
        };
        Ok(serde_json::to_string(&result)?)
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

#[wasm_bindgen]
pub fn parse_bea_workbook(bytes: &[u8]) -> std::result::Result<String, JsValue> {
    let execute = || {
        let workbook = bea::Workbook::parse(bytes, Utc::now())?;
        Ok(serde_json::to_string(&workbook)?)
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

#[wasm_bindgen]
pub fn accept_bank_failures(
    saved: &str,
    closures: &[u8],
    bankfind: &[u8],
) -> std::result::Result<String, JsValue> {
    let execute = || {
        let mut history =
            serde_json::from_str::<Option<failures::History>>(saved)?.unwrap_or_default();
        history.verify()?;
        let changed =
            history.accept(failures::Collection::parse(closures, bankfind, Utc::now())?)?;
        Ok(serde_json::to_string(
            &json!({ "history": history, "changed": changed }),
        )?)
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

#[wasm_bindgen]
pub fn import_filings(options: &str, bytes: &[u8]) -> std::result::Result<String, JsValue> {
    let execute = || {
        let options: FilingImport = serde_json::from_str(options)?;
        let mut history = options.history.unwrap_or_default();
        let company = options.company.as_deref().map(str::parse).transpose()?;
        let seen = Utc::now();
        let imported = if let Some(file) = options.older_file {
            history.import_older(
                company.context("Choose the company for this older file.")?,
                &file,
                bytes,
                filings::Origin::ImportedFile,
                seen,
            )?
        } else {
            history.import_recent(bytes, company, filings::Origin::ImportedFile, seen)?
        };
        let view = history.as_of(Some(imported.company), seen);
        Ok(serde_json::to_string(&json!({
            "history": history, "imported": imported, "view": view,
        }))?)
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

#[wasm_bindgen]
pub fn backtest_pcpi(windows: &str, workbook: &[u8]) -> std::result::Result<String, JsValue> {
    let execute = || {
        let dates = serde_json::from_str(windows)?;
        let prepared = forecast::pcpi::prepare(workbook, Utc::now(), dates)?;
        Ok(serde_json::to_string(&forecast::Report::new(prepared)?)?)
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

#[wasm_bindgen]
pub fn collect_training(choice: &str, body: &[u8]) -> std::result::Result<String, JsValue> {
    let execute = || {
        let input = training::collect(serde_json::from_str(choice)?, body, Utc::now())?;
        Ok(serde_json::to_string(&input)?)
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

#[wasm_bindgen]
pub fn collect_liquidity(part: &str, raw: &[u8]) -> std::result::Result<String, JsValue> {
    let execute = || {
        let batch = liquidity::Batch::collect(serde_json::from_str(part)?, raw, Utc::now())?;
        Ok(serde_json::to_string(&batch)?)
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

#[wasm_bindgen]
pub fn collect_repo_balances(
    feed: &str,
    window: &str,
    raw: &[u8],
) -> std::result::Result<String, JsValue> {
    let execute = || {
        let batch = liquidity::repo::Batch::collect(
            serde_json::from_str(feed)?,
            serde_json::from_str(window)?,
            raw.to_vec(),
            Utc::now(),
        )?;
        Ok(serde_json::to_string(&batch)?)
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

#[wasm_bindgen]
pub fn import_fed_borrowing(
    existing: &str,
    is_archive: bool,
    bytes: &[u8],
) -> std::result::Result<String, JsValue> {
    let execute = || {
        let mut archive = if existing == "null" {
            primary_credit::Archive::new()
        } else {
            primary_credit::Archive::read(existing.as_bytes())?
        };
        if is_archive {
            archive.merge(primary_credit::Archive::read(bytes)?)?;
        } else {
            archive.insert(primary_credit::Release::from_html(bytes, None, Utc::now())?)?;
        }
        Ok(serde_json::to_string(&archive)?)
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

fn run(request: Request) -> Result<Value> {
    Ok(match request {
        Request::StudyDataset => serde_json::to_value(study::dataset()?)?,
        Request::Study {
            cutoff,
            funding_freeze,
        } => {
            let inputs = study::dataset()?
                .as_of(parse_cutoff(cutoff.as_deref().unwrap_or(study::KNOWN_BY))?);
            let assumptions = if funding_freeze {
                study::funding_freeze()
            } else {
                Assumptions::default()
            };
            serde_json::to_value(Run::new(inputs, assumptions)?)?
        }
        Request::Import {
            manifest,
            observations,
            exposures,
            previous,
        } => {
            let batch = Batch::parse(
                manifest.as_bytes(),
                observations.as_bytes(),
                exposures.as_bytes(),
            )?;
            import_batch(batch, previous)?
        }
        Request::Inspect { dataset, cutoff } => {
            let inputs = dataset.as_of(parse_cutoff(&cutoff)?);
            json!({"certificate": inputs.certify()?, "inputs": inputs})
        }
        Request::Clear {
            dataset,
            cutoff,
            starting_cash,
        } => {
            let inputs = dataset.as_of(parse_cutoff(&cutoff)?);
            serde_json::to_value(Run::new(
                inputs,
                Assumptions {
                    endowment_override: starting_cash,
                },
            )?)?
        }
        Request::Replay { result } => serde_json::to_value(result.replay()?)?,
        Request::Csv { result } => json!({"csv": payments_csv(&result.replay()?)?}),
        Request::Scenario {
            kind,
            input,
            saved_fit,
            settings,
        } => kind.solve(input, saved_fit.map(|fit| *fit), settings)?,
        Request::ScenarioTemplate { kind } => kind.template()?,
        Request::BacktestForecast { input } => {
            serde_json::to_value(forecast::Report::new(*input)?)?
        }
        Request::ReplayForecast { report } => serde_json::to_value(report.replay()?)?,
        Request::OutlookStudy { input } => serde_json::to_value(outlook::Report::fit(*input)?)?,
        Request::OutlookSummary { input } => outlook::Report::fit(*input)?.summary(),
        Request::ReplayOutlookStudy { report } => serde_json::to_value(report.replay()?)?,
        Request::MonthlyReference { archives } => serde_json::to_value(
            outlook::monthly::Report::fit(outlook::monthly::Input::reference(archives))?,
        )?,
        Request::MonthlySaved {
            histories,
            target,
            months,
        } => {
            let plan = outlook::monthly::Plan::from_months(months.each_ref().map(String::as_str))?;
            serde_json::to_value(outlook::monthly::Report::fit(
                outlook::monthly::Input::workspace(plan, target, histories),
            )?)?
        }
        Request::MonthlySummary { input } => outlook::monthly::Report::fit(*input)?.summary(),
        Request::ReplayMonthlyForecast { report } => serde_json::to_value(report.replay()?)?,
        Request::LiquidityPlan { selection } => serde_json::to_value(liquidity::plan(&selection)?)?,
        Request::RepoFundingPlan { selection } => {
            serde_json::to_value(liquidity::repo::plan(&selection)?)?
        }
        Request::FitLiquidity { input } => serde_json::to_value(liquidity::Report::fit(*input)?)?,
        Request::ReplayLiquidity { report } => serde_json::to_value(report.replay()?)?,
        Request::ExplainLiquidity { input, market, day } => {
            serde_json::to_value(liquidity::explain(&input, market, day)?)?
        }
        Request::CompareWeeklyFunding { funding, borrowing } => {
            use liquidity::weekly::{Input, Report};
            serde_json::to_value(Report::run(Input {
                funding: funding.replay()?.input,
                borrowing: *borrowing,
            })?)?
        }
        Request::ReplayWeeklyFunding { report } => serde_json::to_value(report.replay()?)?,
        Request::InspectFedBorrowing {
            archive,
            cutoff,
            clock,
        } => serde_json::to_value(archive.as_of(parse_cutoff(&cutoff)?, clock)?)?,
        Request::TrainingSources => {
            let year = Utc::now().year();
            serde_json::to_value(training::BlsSeries::ALL.map(|source| source.source(year)))?
        }
        Request::TrainMonthly {
            input,
            holdout_months,
        } => serde_json::to_value(training::Report::train(*input, holdout_months)?)?,
        Request::ReplayMonthlyFit { report } => serde_json::to_value(report.replay()?)?,
        Request::CheckPriceFit { report } => {
            let replay = report.replay()?;
            match replay.check_for_scenario() {
                Ok(()) => json!({"usable": true}),
                Err(error) => json!({"usable": false, "reason": error.to_string()}),
            }
        }
        Request::PortfolioPairs { report } => json!({"csv": report.replay()?.pairs_csv()?}),
        Request::ReplayScenario { kind, report } => kind.replay(report)?,
        Request::Backup { state } => {
            serde_json::to_value(backup::Archive::new(state, Utc::now())?)?
        }
        Request::VerifyBackup { archive } => {
            archive.verify()?;
            serde_json::to_value(archive)?
        }
        Request::CustomSourceDefaults { treasury } => serde_json::to_value(if treasury {
            custom_source::Source::treasury()
        } else {
            custom_source::Source::default()
        })?,
        Request::CustomSourceAddress { source } => json!({ "url": source.endpoint()?.as_str() }),
        Request::CustomSourceView {
            history,
            cutoff,
            csv,
        } => {
            let at = cutoff
                .as_deref()
                .map(parse_cutoff)
                .transpose()?
                .unwrap_or_else(Utc::now);
            let view = history.as_of(at)?;
            if csv {
                json!({"csv": view.csv()?})
            } else {
                serde_json::to_value(view)?
            }
        }
        Request::CustomSourceFailure {
            mut history,
            started_at,
            health,
        } => {
            let at = Utc::now().max(started_at);
            history.record_failure(started_at, at, health);
            json!({"view": history.as_of(at)?, "history": history})
        }
        Request::Models { id } => match id {
            Some(id) => {
                serde_json::to_value(model_inventory::card(&id).context("Unknown BEACON model.")?)?
            }
            None => serde_json::to_value(model_inventory::CARDS)?,
        },
        Request::Monitor(request) => monitor::run(*request)?,
        Request::Releases { history, cutoff } => {
            let at = cutoff
                .as_deref()
                .map(parse_cutoff)
                .transpose()?
                .unwrap_or_else(Utc::now);
            serde_json::to_value(history.unwrap_or_default().as_of(at))?
        }
        Request::Filings {
            history,
            company,
            cutoff,
        } => {
            let company = company.as_deref().map(str::parse).transpose()?;
            let at = cutoff
                .as_deref()
                .map(parse_cutoff)
                .transpose()?
                .unwrap_or_else(Utc::now);
            serde_json::to_value(history.unwrap_or_default().as_of(company, at))?
        }
        Request::AcceptBea { archive, workbook } => {
            let mut archive = archive.unwrap_or_default();
            let added = archive.accept(*workbook, Utc::now())?;
            json!({"archive": archive, "added": added})
        }
        Request::BankFailureSources => json!({
            "closures": failures::CLOSURES_URL,
            "bankfind": failures::BANKFIND_REQUEST,
            "closures_limit": failures::MAX_CLOSURES_BYTES,
            "bankfind_limit": failures::MAX_BANKFIND_BYTES,
            "tiles": failures::STATE_TILES,
        }),
        Request::InspectBankFailures {
            history,
            cutoff,
            state,
            from,
            through,
            csv,
        } => {
            let history = history.unwrap_or_default();
            history.verify()?;
            let cutoff = cutoff
                .as_deref()
                .map(parse_cutoff)
                .transpose()?
                .unwrap_or_else(Utc::now);
            let mut view = history.as_of(cutoff);
            view.select(state.as_deref(), from, through)?;
            if csv.unwrap_or(false) {
                json!({ "csv": String::from_utf8(view.csv()?)?, "receipt": view.receipt })
            } else {
                serde_json::to_value(view)?
            }
        }
        Request::InspectBea {
            archive,
            quarter,
            cutoff,
            clock,
            csv,
        } => {
            let archive = archive.unwrap_or_default();
            let at = cutoff
                .as_deref()
                .map(parse_cutoff)
                .transpose()?
                .unwrap_or_else(Utc::now);
            let view = archive.as_of(at, clock, quarter.as_deref())?;
            if csv {
                json!({"csv": view.csv()?, "input_sha256": view.input_sha256})
            } else {
                serde_json::to_value(view)?
            }
        }
        Request::Queue(command) => queue::run(*command)?,
        Request::InspectLegacy { snapshot, cutoff } => {
            snapshot.verify()?;
            serde_json::to_value(snapshot.as_of(parse_cutoff(&cutoff)?))?
        }
        Request::Locations {
            document,
            scope,
            cutoff,
        } => {
            anyhow::ensure!(
                document.len() <= 1024 * 1024,
                "Choose a location file no larger than 1 MiB."
            );
            let locations = beacon_core::locations::Locations::parse(document.as_bytes())?;
            anyhow::ensure!(
                locations.matches(&scope, parse_cutoff(&cutoff)?),
                "The location file belongs to another dataset or a later cutoff."
            );
            serde_json::to_value(locations)?
        }
    })
}

#[wasm_bindgen]
pub fn collect_sterling_copy(part: &str, raw: &[u8]) -> std::result::Result<String, JsValue> {
    let execute = || {
        let now = Utc::now();
        let snapshot = published::Snapshot::parse(raw, "sterling-funding", now)?;
        let window = snapshot
            .window
            .context("The sterling source copy lacks its dates.")?;
        let copy = liquidity::PublishedCopy {
            from: window.from,
            through: window.through,
            retrieved_at: snapshot.retrieved_at,
        };
        let batch = liquidity::Batch::collect_sterling_copy(
            serde_json::from_str(part)?,
            snapshot.payload.as_bytes(),
            &snapshot.sha256,
            copy,
            now,
        )?;
        Ok(serde_json::to_string(&batch)?)
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

#[wasm_bindgen]
pub fn read_outlook_archive(
    indicator: &str,
    workbook: &[u8],
) -> std::result::Result<String, JsValue> {
    let execute = || {
        let archive =
            outlook::Archive::read(serde_json::from_str(indicator)?, workbook, Utc::now())?;
        Ok(serde_json::to_string(&archive)?)
    };
    execute().map_err(|error: anyhow::Error| JsValue::from_str(&error.to_string()))
}

fn import_batch(batch: Batch, previous: Option<Dataset>) -> Result<Value> {
    let received = Utc::now();
    let (dataset, summary) = Dataset::import(previous, batch, received, received)?;
    Ok(json!({"dataset": dataset, "summary": summary}))
}

impl Scenario {
    fn template(self) -> Result<Value> {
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

    fn solve(
        self,
        input: Option<Value>,
        saved_fit: Option<calibration::Report>,
        settings: Option<Value>,
    ) -> Result<Value> {
        anyhow::ensure!(
            saved_fit.is_none() || matches!(self, Self::ForcedSales),
            "A saved fit applies to forced sales."
        );
        Ok(match self {
            Self::Priority => serde_json::to_value(layered::LayeredRun::new(
                chosen_input(input, layered::LayeredInput::example)?,
                chosen_settings(settings)?,
            )?)?,
            Self::ForcedSales => {
                let mut inputs = chosen_input(input, fire_sale::Inputs::example)?;
                if let Some(fit) = saved_fit {
                    fit.apply(&mut inputs)?;
                }
                serde_json::to_value(fire_sale::Run::new(inputs, chosen_settings(settings)?)?)?
            }
            Self::Funding => serde_json::to_value(funding::Run::new(
                chosen_input(input, funding::Inputs::example)?,
                chosen_settings(settings)?,
            )?)?,
            Self::Regulatory => serde_json::to_value(regulatory::Run::new(
                chosen_input(input, regulatory::Inputs::example)?,
                chosen_settings(settings)?,
            )?)?,
            Self::EstimatedLinks => serde_json::to_value(estimation::Run::new(
                chosen_input(input, estimation::Inputs::example)?,
                chosen_settings(settings)?,
            )?)?,
            Self::PortfolioOverlap => {
                let mut case = chosen_input(input, portfolio::eba::sample)?;
                if let Some(settings) = settings {
                    case.settings = serde_json::from_value(settings)?;
                }
                serde_json::to_value(portfolio::Report::run(case)?)?
            }
            Self::PriceFit => {
                anyhow::ensure!(
                    settings.is_none(),
                    "Price fitting takes its settings from the sales input."
                );
                serde_json::to_value(calibration::Report::new(chosen_input(
                    input,
                    calibration::Input::example,
                )?)?)?
            }
        })
    }

    fn replay(self, report: Value) -> Result<Value> {
        Ok(match self {
            Self::Priority => serde_json::to_value(
                serde_json::from_value::<layered::LayeredRun>(report)?.replay()?,
            )?,
            Self::ForcedSales => {
                serde_json::to_value(serde_json::from_value::<fire_sale::Run>(report)?.replay()?)?
            }
            Self::Funding => {
                serde_json::to_value(serde_json::from_value::<funding::Run>(report)?.replay()?)?
            }
            Self::Regulatory => {
                serde_json::to_value(serde_json::from_value::<regulatory::Run>(report)?.replay()?)?
            }
            Self::EstimatedLinks => {
                serde_json::to_value(serde_json::from_value::<estimation::Run>(report)?.replay()?)?
            }
            Self::PortfolioOverlap => serde_json::to_value(
                serde_json::from_value::<portfolio::Report>(report)?.replay()?,
            )?,
            Self::PriceFit => serde_json::to_value(
                serde_json::from_value::<calibration::Report>(report)?.replay()?,
            )?,
        })
    }
}

fn chosen_input<T: DeserializeOwned>(
    input: Option<Value>,
    sample: impl FnOnce() -> beacon_core::Result<T>,
) -> Result<T> {
    match input {
        Some(input) => Ok(serde_json::from_value(input)?),
        None => Ok(sample()?),
    }
}

fn chosen_settings<T: DeserializeOwned + Default>(value: Option<Value>) -> Result<T> {
    Ok(value
        .map(serde_json::from_value)
        .transpose()?
        .unwrap_or_default())
}

fn payments_csv(run: &Run) -> Result<String> {
    let mut writer = csv::Writer::from_writer(Vec::new());
    let Vintage {
        manifest, as_of, ..
    } = &run.inputs;
    writer.write_record([
        "dataset",
        "data_kind",
        "as_of",
        "input_digest",
        "scenario_digest",
        "solver",
        "currency",
        "institution",
        "outside_cash",
        "amount_owed",
        "amount_paid",
        "unpaid",
    ])?;
    for row in &run.result.institutions {
        writer.serialize((
            &manifest.dataset_id,
            manifest.data_kind,
            as_of,
            &run.certificate.input_digest,
            &run.scenario_digest,
            &run.solver.version,
            manifest.network.unit,
            &row.institution,
            row.endowment,
            row.nominal,
            row.paid,
            row.shortfall,
        ))?;
    }
    Ok(String::from_utf8(writer.into_inner()?)?)
}
