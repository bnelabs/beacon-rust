mod assistant;
mod backup;
mod bea_data;
mod borrowing_outlook;
mod browser_companion;
mod custom_sources;
mod export;
mod failure_data;
mod fed_borrowing;
mod filings;
mod harness;
mod jobs;
mod legacy;
mod liquidity;
mod model_inventory;
mod model_tools;
mod monitoring;
mod monthly_workbench;
mod news;
mod outlook;
mod reports;
mod scenarios;
mod store;
mod tool_server;
mod workflow;

#[cfg(target_os = "macos")]
mod desktop;
#[cfg(target_os = "macos")]
mod desktop_assistant;
#[cfg(target_os = "macos")]
mod desktop_bea;
#[cfg(target_os = "macos")]
mod desktop_estimation;
#[cfg(target_os = "macos")]
mod desktop_failures;
#[cfg(target_os = "macos")]
mod desktop_filings;
#[cfg(target_os = "macos")]
mod desktop_jobs;
#[cfg(target_os = "macos")]
mod desktop_liquidity;
#[cfg(target_os = "macos")]
mod desktop_models;
#[cfg(target_os = "macos")]
mod desktop_monitor;
#[cfg(target_os = "macos")]
mod desktop_monthly;
#[cfg(target_os = "macos")]
mod desktop_network;
#[cfg(target_os = "macos")]
mod desktop_news;
#[cfg(target_os = "macos")]
mod desktop_outlook;
#[cfg(target_os = "macos")]
mod desktop_portfolio;
#[cfg(target_os = "macos")]
mod desktop_probe;
#[cfg(target_os = "macos")]
mod desktop_scenarios;
#[cfg(target_os = "macos")]
mod desktop_sources;
#[cfg(target_os = "macos")]
mod desktop_storage;

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::Result;
use beacon_core::filings::Cik;
use beacon_core::monitoring::Feed;
use beacon_core::{Assumptions, EXAMPLE_BEFORE, Run, Unit, parse_cutoff, study};
use chrono::{NaiveDate, Utc};
use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Serialize;

use crate::store::Store;
use crate::workflow::{Selection, parse_endowment, preview};

#[derive(Parser)]
#[command(
    version,
    about = "Local CSV certification and interbank clearing. Launches the desktop with no command."
)]
struct Cli {
    /// Path to the local dataset store.
    #[arg(long, global = true, value_name = "FILE")]
    db: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Validate and import the CSV files beside a versioned manifest.
    Import { manifest: PathBuf },
    /// List imported dataset IDs and titles.
    List,
    /// Show and certify the vintage available at a UTC date or timestamp.
    AsOf {
        dataset: String,
        #[arg(long)]
        cutoff: String,
    },
    /// Clear a certified network from the selected vintage.
    Run {
        dataset: String,
        #[arg(long)]
        cutoff: String,
        #[arg(long, value_name = "INSTITUTION=AMOUNT")]
        endowment: Option<String>,
        /// Create this folder and write result.json and result.csv.
        #[arg(long, value_name = "NEW_FOLDER")]
        output: Option<PathBuf>,
    },
    /// Run the bundled synthetic case with simulated first-seen times.
    Demo {
        #[arg(long, default_value = EXAMPLE_BEFORE)]
        cutoff: String,
        #[arg(long, value_name = "INSTITUTION=AMOUNT")]
        endowment: Option<String>,
        #[arg(long, value_name = "NEW_FOLDER")]
        output: Option<PathBuf>,
    },
    /// Run the March 2023 study with public BIS claims and assumed outside cash.
    Study {
        #[arg(long, default_value = study::KNOWN_BY)]
        cutoff: String,
        /// Set France's assumed outside cash to zero.
        #[arg(long)]
        funding_freeze: bool,
        #[arg(long, value_name = "NEW_FOLDER")]
        output: Option<PathBuf>,
    },
    /// Inspect, refresh, or set alerts for the monitoring series.
    Monitor {
        #[command(subcommand)]
        command: MonitorCommand,
    },
    /// Check and save your own CSV and JSON data sources.
    Source {
        #[command(subcommand)]
        command: custom_sources::Command,
    },
    /// Collect, train, or replay the wholesale funding detector.
    Liquidity {
        #[command(subcommand)]
        command: LiquidityCommand,
    },
    /// Compare forecasts using three official monthly release archives.
    ForecastStudy {
        #[command(subcommand)]
        command: ForecastStudyCommand,
    },
    /// Fit and check a nonlinear monthly forecast using dated releases.
    MonthlyForecast {
        #[command(subcommand)]
        command: monthly_workbench::Command,
    },
    /// Collect archived Fed borrowing releases or see what was known at a cutoff.
    FedBorrowing {
        #[command(subcommand)]
        command: FedBorrowingCommand,
    },
    /// Reproduce the research on forecasting next Wednesday's Fed borrowing.
    BorrowingOutlook {
        #[command(subcommand)]
        command: borrowing_outlook::Command,
    },
    /// Refresh official releases or read the locally saved headlines.
    News {
        #[command(subcommand)]
        command: NewsCommand,
    },
    /// Collect and inspect corporate filings from SEC EDGAR.
    Filings {
        #[command(subcommand)]
        command: FilingsCommand,
    },
    /// Collect quarterly BEA estimates and inspect their release history.
    GdpHistory {
        #[command(subcommand)]
        command: GdpHistoryCommand,
    },
    /// Collect and inspect independently reported U.S. bank failures.
    BankFailures {
        #[command(subcommand)]
        command: failure_data::Command,
    },
    /// Run and replay explicitly declared systemic scenarios.
    Scenario {
        #[command(subcommand)]
        command: ScenarioCommand,
    },
    /// Save, verify, or restore a portable workspace backup.
    Backup {
        #[command(subcommand)]
        command: BackupCommand,
    },
    /// Prepare, import, or inspect historical BEACON 6.2.4 data.
    Legacy {
        #[command(subcommand)]
        command: LegacyCommand,
    },
    /// Submit, process or inspect durable local clearing jobs.
    Job {
        #[command(subcommand)]
        command: JobCommand,
    },
    /// Let a local assistant use BEACON models through the Model Context Protocol.
    Mcp {
        /// A sale history this connection may use for fitting.
        #[arg(long, value_name = "FILE")]
        sale_history: Option<PathBuf>,
        /// A fire-sale scenario this connection may run with the fit.
        #[arg(long, value_name = "FILE")]
        fire_sale_scenario: Option<PathBuf>,
        /// A holdings file this connection may analyze.
        #[arg(long, value_name = "FILE")]
        portfolio_file: Option<PathBuf>,
        /// A prepared scenario case this connection may run.
        #[arg(long, value_name = "FILE")]
        scenario_case: Option<PathBuf>,
        /// Let the connection fetch the official public funding data and train.
        #[arg(long)]
        allow_public_funding: bool,
        /// Let the connection verify and inspect this particular saved funding report.
        #[arg(long, value_name = "FILE")]
        funding_report: Option<PathBuf>,
        /// Let the connection read this saved Fed borrowing archive.
        #[arg(long, value_name = "FILE")]
        fed_borrowing_archive: Option<PathBuf>,
        #[command(flatten)]
        monitoring: MonitoringToolArgs,
    },
    /// Connect the browser workspace to a signed-in Codex CLI on this computer.
    BrowserCompanion {
        #[arg(long, default_value_t = 0)]
        port: u16,
        /// Use this Codex executable. By default, use codex on PATH.
        #[arg(long, default_value = "codex", value_name = "EXECUTABLE")]
        codex: PathBuf,
        /// A sale history the browser connection may use for fitting.
        #[arg(long, value_name = "FILE")]
        sale_history: Option<PathBuf>,
        /// A fire-sale scenario the browser connection may run with the fit.
        #[arg(long, value_name = "FILE")]
        fire_sale_scenario: Option<PathBuf>,
        /// A holdings file the local browser companion may analyze.
        #[arg(long, value_name = "FILE")]
        portfolio_file: Option<PathBuf>,
        /// A prepared scenario case the local browser companion may run.
        #[arg(long, value_name = "FILE")]
        scenario_case: Option<PathBuf>,
    },
    /// Use a chosen inference provider to run BEACON tools.
    Assistant {
        #[command(subcommand)]
        command: AssistantCommand,
    },
    /// Read model cards, available training paths and evaluation notes.
    Models {
        #[arg(value_name = "MODEL_ID")]
        id: Option<String>,
    },
    /// Save a printable summary, workbook, and replay files from a clearing result.
    Report {
        result: PathBuf,
        #[arg(long, value_name = "NEW_FOLDER")]
        output: PathBuf,
    },
    /// Save example settings and CSV files to a new folder.
    StarterFiles {
        #[arg(long, value_name = "NEW_FOLDER")]
        output: PathBuf,
        /// Save the March 2023 study files and the source rows.
        #[arg(long)]
        study: bool,
    },
    #[cfg(target_os = "macos")]
    /// Launch an isolated desktop, measure readiness and idle memory, and exit.
    DesktopCheck,
    /// Recompute and verify the result using only the exported JSON.
    Replay { result: PathBuf },
}

#[derive(Subcommand)]
enum LiquidityCommand {
    /// Download the official history and train. Write the full report as JSON.
    Fit {
        #[arg(long, default_value = "2018-04-03")]
        from: NaiveDate,
        #[arg(long)]
        through: Option<NaiveDate>,
        /// Choose the markets. Omit to use the US and euro area.
        #[arg(long, value_enum)]
        market: Vec<LiquidityMarket>,
        /// Compare US funding forests with and without official repo balances.
        #[arg(long)]
        include_us_repo_balances: bool,
        /// If a source is unavailable, train only with complete market inputs.
        #[arg(long)]
        use_available_markets: bool,
        /// Save the report to a new file instead of printing it.
        #[arg(long, value_name = "NEW_FILE")]
        output: Option<PathBuf>,
    },
    /// Verify a browser or native report offline.
    Replay { result: PathBuf },
    /// Rebuild a score and list its closest earlier sessions.
    Explain {
        result: PathBuf,
        #[arg(long, value_enum)]
        market: LiquidityMarket,
        #[arg(long)]
        day: NaiveDate,
    },
    /// Check how the funding forest responds to wider rates and lower volume on a scored date.
    Shock {
        result: PathBuf,
        #[arg(long, value_enum)]
        market: LiquidityMarket,
        #[arg(long)]
        day: NaiveDate,
        /// Increase in the borrowing premium, in basis points.
        #[arg(long)]
        widening_bps: f64,
        /// Reduction from the reported trading volume, in percent.
        #[arg(long)]
        volume_drop_percent: f64,
        /// Apply the changes to all three sessions in the pattern.
        #[arg(long)]
        all_three: bool,
    },
    /// Compare four weekly methods using a saved funding report and dated Fed releases.
    CompareWeekly {
        report: PathBuf,
        #[arg(long, value_name = "FILE")]
        fed_borrowing: PathBuf,
        #[arg(long, value_name = "NEW_FILE")]
        output: Option<PathBuf>,
    },
    /// Rebuild a saved weekly comparison from its original inputs.
    ReplayWeekly { result: PathBuf },
}

#[derive(Clone, Copy, ValueEnum)]
enum LiquidityMarket {
    Us,
    EuroArea,
    UnitedKingdom,
}

impl From<LiquidityMarket> for beacon_core::liquidity::Market {
    fn from(value: LiquidityMarket) -> Self {
        match value {
            LiquidityMarket::Us => Self::Us,
            LiquidityMarket::EuroArea => Self::EuroArea,
            LiquidityMarket::UnitedKingdom => Self::UnitedKingdom,
        }
    }
}

#[derive(Subcommand)]
enum FedBorrowingCommand {
    /// Open the bundled releases from March 2023 offline.
    Sample {
        #[arg(long, value_name = "NEW_FILE")]
        output: PathBuf,
    },
    /// Download official H.4.1 pages for up to twelve release dates.
    Collect {
        #[arg(long, required = true, value_name = "YYYY-MM-DD")]
        release: Vec<NaiveDate>,
        /// Append to an existing archive.
        #[arg(long)]
        archive: Option<PathBuf>,
        #[arg(long, value_name = "NEW_FILE")]
        output: PathBuf,
    },
    /// Collect dated releases using the Fed calendar, keeping any unavailable dates visible.
    CollectRange {
        #[arg(long)]
        from: NaiveDate,
        #[arg(long)]
        through: NaiveDate,
        /// Read an earlier archive and check the remaining releases.
        #[arg(long)]
        archive: Option<PathBuf>,
        #[arg(long, value_name = "NEW_FILE")]
        output: PathBuf,
    },
    /// Add dated Fed HTML files to an archive without using the network.
    Import {
        #[arg(required = true, value_name = "HTML_FILE")]
        html: Vec<PathBuf>,
        #[arg(long)]
        archive: Option<PathBuf>,
        #[arg(long, value_name = "NEW_FILE")]
        output: PathBuf,
    },
    /// Verify the archive and list releases visible by the cutoff.
    Inspect {
        archive: PathBuf,
        #[arg(long)]
        cutoff: String,
        /// Use the archive's receipt times instead of historical publication times.
        #[arg(long)]
        local_receipt: bool,
    },
}

#[derive(Subcommand)]
enum GdpHistoryCommand {
    /// Fetch and verify the official BEA workbook.
    Refresh,
    /// Add an official BEA workbook or a verified copy saved from the browser.
    Import { file: PathBuf },
    /// List the BEA estimates visible by a date or UTC timestamp.
    Status {
        #[arg(long)]
        cutoff: Option<String>,
        /// Show the release history for this quarter, for example 2024Q1.
        #[arg(long)]
        quarter: Option<String>,
        /// Use when this workspace first received each estimate.
        #[arg(long)]
        local_receipt: bool,
        /// Save the selected view as CSV.
        #[arg(long)]
        csv: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum MonitorCommand {
    /// Inspect cached verified data and provider health without a network request.
    Status {
        #[arg(long)]
        feed: Option<Feed>,
        #[arg(long)]
        cutoff: Option<String>,
    },
    /// Refresh all verified feeds or one selected feed.
    Refresh {
        #[arg(long)]
        feed: Option<Feed>,
    },
    /// Set or remove a local threshold in this feed's units.
    Threshold {
        feed: Feed,
        #[arg(long, allow_negative_numbers = true)]
        above: Option<f64>,
        #[arg(long, allow_negative_numbers = true)]
        below: Option<f64>,
        #[arg(long)]
        clear: bool,
    },
    /// Plan automatic refreshes for a series while BEACON is open.
    Schedule {
        feed: Feed,
        #[arg(long, value_name = "HOURS")]
        every_hours: Option<u16>,
        #[arg(long)]
        off: bool,
    },
}

#[derive(Subcommand)]
enum NewsCommand {
    /// Read the headlines BEACON had received by a given time, without going online.
    Status {
        #[arg(long)]
        cutoff: Option<String>,
    },
    /// Fetch the Federal Reserve Board's monetary policy announcements.
    Refresh,
}

#[derive(Subcommand)]
enum FilingsCommand {
    /// Show the saved corporate filings available by a UTC date or time.
    Status {
        #[arg(long, value_name = "CIK")]
        company: Option<Cik>,
        #[arg(long)]
        cutoff: Option<String>,
    },
    /// Check and save an official EDGAR submissions JSON file.
    Import {
        #[arg(value_name = "JSON_FILE")]
        response: PathBuf,
        #[arg(long, value_name = "CIK")]
        company: Option<Cik>,
        /// Import an older file listed by this company's main submissions file.
        #[arg(long, requires = "company")]
        older: bool,
    },
    /// Fetch the main submissions file or one listed older file directly from EDGAR.
    Refresh {
        #[arg(long, value_name = "CIK")]
        company: Cik,
        #[arg(long, value_name = "SEC_FILE_NAME")]
        older_file: Option<String>,
    },
}

#[derive(Subcommand)]
enum BackupCommand {
    /// Save certified data and monitoring history from the selected workspace.
    Create {
        #[arg(value_name = "NEW_BACKUP_FILE")]
        output: PathBuf,
    },
    /// Verify the content digest and workspace records.
    Verify { archive: PathBuf },
    /// Restore a verified archive into a new database file.
    Restore {
        archive: PathBuf,
        #[arg(value_name = "NEW_DATABASE_FILE")]
        destination: PathBuf,
    },
}

#[derive(Subcommand)]
enum LegacyCommand {
    /// Prepare a portable folder from original files without changing them.
    Export {
        #[command(subcommand)]
        command: LegacyExportCommand,
    },
    /// Verify and archive the declared legacy files alongside this manifest.
    Import { manifest: PathBuf },
    /// List imported snapshots and their original capture and Rust import clocks.
    List,
    /// Inspect the mapped rows available at a legacy cutoff.
    AsOf {
        snapshot: String,
        #[arg(long)]
        cutoff: String,
    },
    /// Import and query archived bilateral exposure vintages.
    Exposure {
        #[command(subcommand)]
        command: LegacyExposureCommand,
    },
    /// Import and inspect completed or failed legacy jobs.
    Job {
        #[command(subcommand)]
        command: LegacyJobCommand,
    },
}

#[derive(Subcommand)]
enum LegacyExportCommand {
    /// Copy the tables beside an original snapshot.json into a verified export.
    Snapshot {
        #[arg(value_name = "SNAPSHOT_JSON")]
        original: PathBuf,
        /// JSON object keyed by original dataset code, with explicit series mappings.
        #[arg(long, value_name = "MAPPINGS_JSON")]
        mappings: Option<PathBuf>,
        #[arg(long, value_name = "NEW_FOLDER")]
        output: PathBuf,
    },
    /// Copy the normalized matrix and preserve its original upload evidence.
    Exposure {
        #[arg(value_name = "ORIGINAL_MANIFEST")]
        original: PathBuf,
        /// Use this normalized matrix instead of the one beside the manifest.
        #[arg(long, value_name = "MATRIX_FILE")]
        matrix: Option<PathBuf>,
        /// Record the currency if independently documented, such as USD.
        #[arg(long, value_name = "CURRENCY", value_parser = parse_legacy_currency)]
        unit: Option<Unit>,
        #[arg(long, value_name = "NEW_FOLDER")]
        output: PathBuf,
    },
    /// Archive a finished job response with any result files you select.
    Job {
        #[arg(value_name = "JOB_JSON")]
        original: PathBuf,
        /// Short label for the original deployment, such as previous-workspace.
        #[arg(long, value_name = "LABEL")]
        instance: String,
        /// Copy a local result file. Repeat this option for more files.
        #[arg(long, value_name = "FILE")]
        attach: Vec<PathBuf>,
        #[arg(long, value_name = "NEW_FOLDER")]
        output: PathBuf,
    },
}

#[derive(Subcommand)]
enum JobCommand {
    /// Freeze the inputs and queue clearing at this exact cutoff.
    Submit {
        #[arg(long, required_unless_present = "example", conflicts_with = "example")]
        dataset: Option<String>,
        #[arg(long)]
        example: bool,
        #[arg(long)]
        cutoff: String,
        #[arg(long, value_name = "INSTITUTION=AMOUNT")]
        endowment: Option<String>,
        #[arg(long)]
        request_key: Option<String>,
    },
    /// Save a scenario case and its settings for the local worker.
    SubmitScenario {
        case: PathBuf,
        #[arg(long)]
        request_key: Option<String>,
    },
    /// List persisted jobs and recover any abandoned running entries.
    List,
    /// Process the queue using one local worker, then exit.
    Work,
    /// Cancel a queued or running job.
    Cancel { id: u64 },
    /// Queue a new job with the same inputs as an interrupted, canceled or failed job.
    Retry { id: u64 },
    /// Replay the verified result, optionally exporting it to a new folder.
    Result {
        id: u64,
        #[arg(long, value_name = "NEW_FOLDER")]
        output: Option<PathBuf>,
    },
    #[command(hide = true)]
    ScenarioWorker,
}

#[derive(Args)]
struct ConnectionArgs {
    #[arg(long, value_enum)]
    provider: assistant::Provider,
    #[arg(long, value_name = "URL")]
    base_url: Option<String>,
}

#[derive(Args)]
struct MonitoringToolArgs {
    /// Allow reading the monitoring history in this existing workspace.
    #[arg(long, value_name = "FILE")]
    monitoring_db: Option<PathBuf>,
    /// Allow refreshing official data and changing monitoring rules in that workspace.
    #[arg(long, requires = "monitoring_db")]
    allow_monitoring_changes: bool,
}

impl MonitoringToolArgs {
    fn into_scope(self) -> Option<model_tools::MonitoringScope> {
        self.monitoring_db
            .map(|workspace| model_tools::MonitoringScope {
                workspace,
                allow_changes: self.allow_monitoring_changes,
            })
    }
}

#[derive(Subcommand)]
enum AssistantCommand {
    /// Print setup for a local command-line assistant and the selected data scope.
    Setup {
        #[arg(value_enum)]
        client: harness::Harness,
        #[arg(long, value_name = "FILE")]
        sale_history: Option<PathBuf>,
        #[arg(long, value_name = "FILE")]
        fire_sale_scenario: Option<PathBuf>,
        #[arg(long, value_name = "FILE")]
        portfolio_file: Option<PathBuf>,
        #[arg(long, value_name = "FILE")]
        scenario_case: Option<PathBuf>,
        #[command(flatten)]
        monitoring: MonitoringToolArgs,
    },
    /// List available models without running one.
    Models {
        #[command(flatten)]
        connection: ConnectionArgs,
        /// Include model card links and any tool-capable serving providers.
        #[arg(long)]
        details: bool,
    },
    /// Ask a selected model to use BEACON tools.
    Run {
        #[command(flatten)]
        connection: ConnectionArgs,
        #[arg(long)]
        model: String,
        #[arg(long)]
        task: String,
        #[arg(long, value_name = "FILE")]
        sale_history: Option<PathBuf>,
        #[arg(long, value_name = "FILE")]
        fire_sale_scenario: Option<PathBuf>,
        #[arg(long, value_name = "FILE")]
        portfolio_file: Option<PathBuf>,
        #[arg(long, value_name = "FILE")]
        scenario_case: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum LegacyJobCommand {
    /// Archive the legacy job and its declared result files.
    Import { manifest: PathBuf },
    /// List archived legacy jobs.
    List,
    /// Show the job settings, original status, results and file digests.
    Show { archive_id: String },
    /// Save a verified copy of an archived artifact to a new file.
    Extract {
        archive_id: String,
        filename: String,
        destination: PathBuf,
    },
}

#[derive(Subcommand)]
enum LegacyExposureCommand {
    /// Verify and archive an exposure matrix and its original manifest.
    Import { manifest: PathBuf },
    /// List reporting institutions with archived exposure vintages.
    List,
    /// Show the latest matrix the institution had uploaded by the cutoff.
    AsOf {
        source: String,
        #[arg(long)]
        cutoff: String,
    },
}

#[derive(Subcommand)]
enum ScenarioCommand {
    /// Run a prepared case JSON file and print the full replayable result.
    RunCase { case: PathBuf },
    /// Clear a layered network or run the bundled three-bank seniority example.
    Layered {
        #[arg(long, value_name = "FILE")]
        input: Option<PathBuf>,
        #[arg(long)]
        max_iterations: Option<u32>,
    },
    /// Run the coupled fire-sale model or its bundled hand-computed example.
    FireSale {
        #[arg(long, value_name = "FILE")]
        input: Option<PathBuf>,
        #[arg(long)]
        max_rounds: Option<u32>,
        /// Use a saved fit that matches this asset, currency and data kind.
        #[arg(long, value_name = "FILE")]
        price_fit: Option<PathBuf>,
    },
    /// Fit how much a sale lowers the market price and check the fit on later sales.
    FitPriceImpact {
        #[arg(long, value_name = "FILE")]
        input: Option<PathBuf>,
    },
    /// Verify a saved price-impact fit from its original input.
    ReplayPriceFit { result: PathBuf },
    /// Trace an external price shock or clearing shortfall through funding margin.
    FundingSpiral {
        #[arg(long, value_name = "FILE")]
        input: Option<PathBuf>,
        #[arg(long)]
        max_iterations: Option<u32>,
    },
    /// Compare pre- and post-stress liquidity, funding and leverage ratios.
    BalanceSheet {
        #[arg(long, value_name = "FILE")]
        input: Option<PathBuf>,
        #[arg(long)]
        max_iterations: Option<u32>,
    },
    /// Estimate bilateral links and compare structural clearing outcomes.
    EstimateNetwork {
        #[arg(long, value_name = "FILE")]
        input: Option<PathBuf>,
        #[arg(long)]
        seed: Option<u64>,
        #[arg(long)]
        draws: Option<u32>,
        #[arg(long)]
        concentration: Option<f64>,
    },
    /// Recompute and verify a fire-sale run from exported JSON.
    ReplayFireSale { result: PathBuf },
    /// Recompute and verify a funding spiral run from exported JSON.
    ReplayFundingSpiral { result: PathBuf },
    /// Recompute and verify balance sheet stress from exported JSON.
    ReplayBalanceSheet { result: PathBuf },
    /// Recompute and verify estimated networks and bands from exported JSON.
    ReplayEstimateNetwork { result: PathBuf },
    /// Recompute and verify a layered run from exported JSON.
    ReplayLayered { result: PathBuf },
    /// Compare holdings from a file or run the public EBA study.
    PortfolioOverlap {
        #[arg(long, value_name = "FILE")]
        input: Option<PathBuf>,
        #[arg(long, value_name = "NEW_CSV")]
        csv: Option<PathBuf>,
    },
    /// Verify a saved portfolio overlap report.
    ReplayPortfolioOverlap { result: PathBuf },
    /// Prepare the June 2025 bank portfolio case from the original EBA sovereign CSV.
    PrepareEbaPortfolios {
        source_csv: PathBuf,
        #[arg(long, value_name = "NEW_JSON")]
        output: PathBuf,
    },
}

fn main() -> Result<()> {
    let args = Cli::parse();
    match args.command {
        Some(Command::Liquidity { command }) => liquidity_command(command),
        Some(Command::ForecastStudy { command }) => forecast_study(command),
        Some(Command::FedBorrowing { command }) => fed_borrowing_command(command),
        Some(Command::BorrowingOutlook { command }) => borrowing_outlook::run(command),
        Some(Command::Job {
            command: JobCommand::ScenarioWorker,
        }) => jobs::serve_scenario(),
        Some(Command::Scenario { command }) => match command {
            ScenarioCommand::RunCase { case } => print_json(&scenarios::run_case(&case)?),
            ScenarioCommand::Layered {
                input,
                max_iterations,
            } => print_json(&scenarios::clear_layers(input.as_deref(), max_iterations)?),
            ScenarioCommand::FireSale {
                input,
                max_rounds,
                price_fit,
            } => print_json(&scenarios::run_fire_sale(
                input.as_deref(),
                max_rounds,
                price_fit.as_deref(),
            )?),
            ScenarioCommand::FitPriceImpact { input } => {
                print_json(&scenarios::fit_price_impact(input.as_deref())?)
            }
            ScenarioCommand::ReplayPriceFit { result } => {
                print_json(&scenarios::replay_price_fit(&result)?)
            }
            ScenarioCommand::FundingSpiral {
                input,
                max_iterations,
            } => print_json(&scenarios::run_funding_spiral(
                input.as_deref(),
                max_iterations,
            )?),
            ScenarioCommand::BalanceSheet {
                input,
                max_iterations,
            } => print_json(&scenarios::run_balance_sheet(
                input.as_deref(),
                max_iterations,
            )?),
            ScenarioCommand::EstimateNetwork {
                input,
                seed,
                draws,
                concentration,
            } => {
                let mut settings = beacon_core::estimation::Settings::default();
                if let Some(seed) = seed {
                    settings.seed = seed;
                }
                if let Some(draws) = draws {
                    settings.draws = draws;
                }
                if let Some(concentration) = concentration {
                    settings.concentration = concentration;
                }
                print_json(&scenarios::estimate_network(input.as_deref(), settings)?)
            }
            ScenarioCommand::ReplayFireSale { result } => {
                print_json(&scenarios::replay_fire_sale(&result)?)
            }
            ScenarioCommand::ReplayFundingSpiral { result } => {
                print_json(&scenarios::replay_funding_spiral(&result)?)
            }
            ScenarioCommand::ReplayBalanceSheet { result } => {
                print_json(&scenarios::replay_balance_sheet(&result)?)
            }
            ScenarioCommand::ReplayEstimateNetwork { result } => {
                print_json(&scenarios::replay_estimate_network(&result)?)
            }
            ScenarioCommand::ReplayLayered { result } => {
                print_json(&scenarios::replay_layers(&result)?)
            }
            ScenarioCommand::PortfolioOverlap { input, csv } => {
                let report = scenarios::run_portfolio_overlap(input.as_deref())?;
                if let Some(path) = csv {
                    export::write_bytes(report.pairs_csv()?.as_bytes(), &path)?;
                }
                print_json(&report)
            }
            ScenarioCommand::ReplayPortfolioOverlap { result } => {
                print_json(&scenarios::replay_portfolio_overlap(&result)?)
            }
            ScenarioCommand::PrepareEbaPortfolios { source_csv, output } => {
                use beacon_core::portfolio::{Report, eba};
                let bytes = store::read_bounded(&source_csv, eba::MAX_BYTES)?;
                let report = Report::run(eba::prepare(&bytes)?)?;
                export::write_json(&report.case, &output)?;
                print_json(&report.quality)
            }
        },
        Some(Command::Backup { command }) => {
            let summary = match command {
                BackupCommand::Create { output } => {
                    let db = args.db.map_or_else(store::default_path, Ok)?;
                    backup::create(&db, &output)?
                }
                BackupCommand::Verify { archive } => backup::verify(&archive)?,
                BackupCommand::Restore {
                    archive,
                    destination,
                } => backup::restore(&archive, &destination)?,
            };
            print_json(&summary)
        }
        #[cfg(target_os = "macos")]
        Some(Command::DesktopCheck) => print_json(&desktop::profile()?),
        Some(Command::Replay { result }) => print_json(&workflow::replay(&result)?),
        Some(Command::Report { result, output }) => {
            let run = workflow::replay(&result)?;
            export::write_report(&run, &output)?;
            print_json(&serde_json::json!({
                "scenario_digest":run.scenario_digest,
                "files":["summary.pdf","clearing.xlsx","result.json","result.csv"]
            }))
        }
        Some(Command::StarterFiles {
            output,
            study: true,
        }) => {
            export::write_study_files(&output)?;
            print_json(&serde_json::json!({
                "files": study::FILES.map(|(name, _)| name)
            }))
        }
        Some(Command::StarterFiles {
            output,
            study: false,
        }) => {
            export::write_starter_files(&output)?;
            print_json(&serde_json::json!({
                "files": ["manifest.json", "observations.csv", "exposures.csv"]
            }))
        }
        Some(Command::Mcp {
            sale_history,
            fire_sale_scenario,
            portfolio_file,
            scenario_case,
            allow_public_funding,
            funding_report,
            fed_borrowing_archive,
            monitoring,
        }) => tool_server::serve(model_tools::Tools {
            workspace: args.db,
            sale_history,
            fire_sale_scenario,
            portfolio_file,
            scenario_case,
            monitoring: monitoring.into_scope(),
            allow_public_funding,
            funding_report,
            fed_borrowing_archive,
        }),
        Some(Command::BrowserCompanion {
            port,
            codex,
            sale_history,
            fire_sale_scenario,
            portfolio_file,
            scenario_case,
        }) => browser_companion::serve(
            port,
            codex,
            model_tools::Tools {
                workspace: args.db,
                sale_history,
                fire_sale_scenario,
                portfolio_file,
                scenario_case,
                monitoring: None,
                ..model_tools::Tools::default()
            },
        ),
        Some(Command::Assistant { command }) => assistant_command(args.db, command),
        Some(Command::Legacy {
            command: LegacyCommand::Export { command },
        }) => prepare_legacy_export(command),
        Some(Command::Models { id }) => match id {
            Some(id) => print_json(
                model_inventory::card(&id)
                    .ok_or_else(|| anyhow::anyhow!("Unknown model ID {id}."))?,
            ),
            None => print_json(&model_inventory::CARDS),
        },
        Some(Command::Demo {
            cutoff,
            endowment,
            output,
        }) => run(
            Path::new(""),
            Selection::Example,
            &cutoff,
            endowment.as_deref(),
            output.as_deref(),
        ),
        Some(Command::Study {
            cutoff,
            funding_freeze,
            output,
        }) => {
            let inputs = preview(Path::new(""), &Selection::PublicStudy, &cutoff)?.inputs;
            let assumptions = if funding_freeze {
                study::funding_freeze()
            } else {
                Assumptions::default()
            };
            let report = Run::new(inputs, assumptions)?;
            if let Some(path) = output {
                export::write(&report, &path)?;
            }
            print_json(&report)
        }
        command => {
            let db = match args.db {
                Some(path) => path,
                None => store::default_path()?,
            };
            match command {
                Some(Command::Import { manifest }) => {
                    print_json(&Store::open(&db)?.import(&manifest)?)
                }
                Some(Command::Legacy { command }) => match command {
                    LegacyCommand::Export { .. } => {
                        unreachable!("Handled before opening a workspace")
                    }
                    LegacyCommand::Import { manifest } => {
                        print_json(&legacy::import(&db, &manifest)?)
                    }
                    LegacyCommand::List => print_json(&legacy::list(&db)?),
                    LegacyCommand::AsOf { snapshot, cutoff } => {
                        let archive = Store::open(&db)?.legacy_snapshot(&snapshot)?;
                        print_json(&archive.as_of(beacon_core::parse_cutoff(&cutoff)?))
                    }
                    LegacyCommand::Exposure { command } => match command {
                        LegacyExposureCommand::Import { manifest } => {
                            let (exposure, inserted) = legacy::import_exposure(&db, &manifest)?;
                            print_json(&serde_json::json!({
                                "inserted": inserted,
                                "source_institution": exposure.manifest.source_institution,
                                "uploaded_at": exposure.manifest.uploaded_at,
                                "imported_at": exposure.imported_at,
                                "import_sha256": exposure.import_sha256,
                                "edges": exposure.liabilities.len()
                            }))
                        }
                        LegacyExposureCommand::List => {
                            print_json(&Store::open(&db)?.legacy_exposure_sources()?)
                        }
                        LegacyExposureCommand::AsOf { source, cutoff } => {
                            let cutoff = parse_cutoff(&cutoff)?;
                            let matrix =
                                Store::open(&db)?.legacy_exposure_as_of(&source, cutoff)?;
                            print_json(&serde_json::json!({
                                "cutoff": cutoff,
                                "availability_basis": "legacy_upload_receipt",
                                "available": matrix.is_some(),
                                "matrix": matrix,
                            }))
                        }
                    },
                    LegacyCommand::Job { command } => match command {
                        LegacyJobCommand::Import { manifest } => {
                            print_json(&legacy::import_job(&db, &manifest)?)
                        }
                        LegacyJobCommand::List => print_json(&Store::open(&db)?.archived_jobs()?),
                        LegacyJobCommand::Show { archive_id } => {
                            let archive = Store::open(&db)?.archived_job(&archive_id)?;
                            print_json(&serde_json::json!({
                                "archive": store::ArchivedJobSummary::from(&archive),
                                "job": archive.job,
                                "artifacts": archive.artifacts.iter().map(|entry| &entry.spec).collect::<Vec<_>>(),
                            }))
                        }
                        LegacyJobCommand::Extract {
                            archive_id,
                            filename,
                            destination,
                        } => {
                            let archive = Store::open(&db)?.archived_job(&archive_id)?;
                            legacy::save_job_artifact(&archive, &filename, &destination)?;
                            print_json(&serde_json::json!({"saved": true, "filename": filename}))
                        }
                    },
                },
                Some(Command::List) => print_json(&Store::open(&db)?.catalogue()?),
                Some(Command::Job { command }) => job(&db, command),
                Some(Command::AsOf { dataset, cutoff }) => {
                    print_json(&preview(&db, &Selection::Imported(dataset), &cutoff)?)
                }
                Some(Command::Run {
                    dataset,
                    cutoff,
                    endowment,
                    output,
                }) => run(
                    &db,
                    Selection::Imported(dataset),
                    &cutoff,
                    endowment.as_deref(),
                    output.as_deref(),
                ),
                Some(Command::Monitor { command }) => monitor(&db, command),
                Some(Command::MonthlyForecast { command }) => {
                    monthly_workbench::command(&db, command)
                }
                Some(Command::Source { command }) => custom_sources::command(&db, command),
                Some(Command::BankFailures { command }) => failure_data::run(&db, command),
                Some(Command::GdpHistory { command }) => match command {
                    GdpHistoryCommand::Refresh => {
                        print_json(&bea_data::summary(&bea_data::refresh(&db)?))
                    }
                    GdpHistoryCommand::Import { file } => {
                        print_json(&bea_data::summary(&bea_data::import(&db, &file)?))
                    }
                    GdpHistoryCommand::Status {
                        cutoff,
                        quarter,
                        local_receipt,
                        csv,
                    } => {
                        let cutoff = cutoff
                            .as_deref()
                            .map(parse_cutoff)
                            .transpose()?
                            .unwrap_or_else(Utc::now);
                        let clock = if local_receipt {
                            beacon_core::bea::Clock::Local
                        } else {
                            beacon_core::bea::Clock::Public
                        };
                        let archive = Store::readonly_bea(&db)?;
                        let view = archive.as_of(cutoff, clock, quarter.as_deref())?;
                        if let Some(path) = csv {
                            export::write_bytes(view.csv()?.as_bytes(), &path)?;
                        }
                        print_json(&view)
                    }
                },
                Some(Command::News { command }) => match command {
                    NewsCommand::Status { cutoff } => {
                        let cutoff = cutoff.as_deref().map(parse_cutoff).transpose()?;
                        print_json(&news::views(&db, cutoff.unwrap_or_else(Utc::now))?)
                    }
                    NewsCommand::Refresh => print_json(&news::refresh(&db)?),
                },
                Some(Command::Filings { command }) => match command {
                    FilingsCommand::Status { company, cutoff } => {
                        let at = cutoff.as_deref().map(parse_cutoff).transpose()?;
                        print_json(&filings::status(&db, company, at.unwrap_or_else(Utc::now))?)
                    }
                    FilingsCommand::Import {
                        response,
                        company,
                        older,
                    } => print_json(&filings::import(&db, &response, company, older)?),
                    FilingsCommand::Refresh {
                        company,
                        older_file,
                    } => print_json(&filings::refresh(&db, company, older_file.as_deref())?),
                },
                #[cfg(target_os = "macos")]
                Some(Command::DesktopCheck) => unreachable!("Handled desktop performance check"),
                None => launch(db),
                Some(
                    Command::Replay { .. }
                    | Command::Demo { .. }
                    | Command::Study { .. }
                    | Command::Liquidity { .. }
                    | Command::ForecastStudy { .. }
                    | Command::FedBorrowing { .. }
                    | Command::BorrowingOutlook { .. }
                    | Command::Scenario { .. }
                    | Command::Mcp { .. }
                    | Command::BrowserCompanion { .. }
                    | Command::Assistant { .. }
                    | Command::Models { .. }
                    | Command::Report { .. }
                    | Command::StarterFiles { .. }
                    | Command::Backup { .. },
                ) => {
                    unreachable!()
                }
            }
        }
    }
}

fn parse_legacy_currency(value: &str) -> Result<Unit> {
    serde_json::from_value(serde_json::Value::String(value.trim().to_ascii_uppercase()))
        .map_err(|_| anyhow::anyhow!("Use USD, EUR, GBP, JPY, CHF, TRY, CAD or AUD."))
}

fn prepare_legacy_export(command: LegacyExportCommand) -> Result<()> {
    let written = match command {
        LegacyExportCommand::Snapshot {
            original,
            mappings,
            output,
        } => legacy::prepare::snapshot(&original, mappings.as_deref(), &output)?,
        LegacyExportCommand::Exposure {
            original,
            matrix,
            unit,
            output,
        } => legacy::prepare::exposure(&original, matrix.as_deref(), unit, &output)?,
        LegacyExportCommand::Job {
            original,
            instance,
            attach,
            output,
        } => legacy::prepare::job(&original, instance, &attach, &output)?,
    };
    print_json(&written)
}

fn job(db: &Path, command: JobCommand) -> Result<()> {
    use beacon_core::queue::Replayed;
    match command {
        JobCommand::Submit {
            dataset,
            example: _,
            cutoff,
            endowment,
            request_key,
        } => {
            let selection = dataset.map_or(Selection::Example, Selection::Imported);
            let assumptions = Assumptions {
                endowment_override: endowment.as_deref().map(parse_endowment).transpose()?,
            };
            print_json(&jobs::submit(
                db,
                &selection,
                &cutoff,
                assumptions,
                request_key.as_deref(),
            )?)
        }
        JobCommand::SubmitScenario { case, request_key } => print_json(&jobs::submit_scenario(
            db,
            scenarios::read_case(&case)?,
            request_key.as_deref(),
        )?),
        JobCommand::List => print_json(&jobs::list(db)?),
        JobCommand::Work => print_json(&jobs::drain(db, &AtomicBool::new(false), |_| {})?),
        JobCommand::Cancel { id } => {
            print_json(&jobs::with_store(db, |store| store.cancel_job(id))?)
        }
        JobCommand::Retry { id } => print_json(&jobs::with_store(db, |store| store.retry_job(id))?),
        JobCommand::Result { id, output } => match jobs::result(db, id)? {
            Replayed::Clearing(run) => {
                if let Some(path) = output {
                    export::write(&run, &path)?;
                }
                print_json(&run)
            }
            Replayed::Scenario { report, .. } => {
                if let Some(path) = output {
                    export::write_scenario_result(&report, &path)?;
                }
                print_json(&report)
            }
        },
        JobCommand::ScenarioWorker => unreachable!("Scenario workers run without a workspace"),
    }
}

fn assistant_command(workspace: Option<PathBuf>, command: AssistantCommand) -> Result<()> {
    match command {
        AssistantCommand::Setup {
            client,
            sale_history,
            fire_sale_scenario,
            portfolio_file,
            scenario_case,
            monitoring,
        } => print_json(&client.setup(
            &std::env::current_exe()?,
            &model_tools::Tools {
                workspace,
                sale_history,
                fire_sale_scenario,
                portfolio_file,
                scenario_case,
                monitoring: monitoring.into_scope(),
                ..model_tools::Tools::default()
            },
        )?),
        AssistantCommand::Models {
            connection,
            details,
        } => {
            let key = assistant_key(connection.provider);
            let connection =
                assistant::Connection::new(connection.provider, connection.base_url.as_deref())?;
            let models = connection.models(key.as_deref())?;
            let models = if details {
                serde_json::to_value(models)?
            } else {
                serde_json::to_value(models.into_iter().map(|model| model.id).collect::<Vec<_>>())?
            };
            print_json(&serde_json::json!({"host":connection.destination(),"models":models}))
        }
        AssistantCommand::Run {
            connection,
            model,
            task,
            sale_history,
            fire_sale_scenario,
            portfolio_file,
            scenario_case,
        } => {
            let key = assistant_key(connection.provider);
            let connection =
                assistant::Connection::new(connection.provider, connection.base_url.as_deref())?;
            let tools = model_tools::Tools {
                workspace,
                sale_history,
                fire_sale_scenario,
                portfolio_file,
                scenario_case,
                monitoring: None,
                ..model_tools::Tools::default()
            };
            print_json(&connection.run(key.as_deref(), &model, &task, &tools)?)
        }
    }
}

fn assistant_key(provider: assistant::Provider) -> Option<String> {
    std::env::var("BEACON_ASSISTANT_API_KEY").ok().or_else(|| {
        (provider == assistant::Provider::HuggingFace)
            .then(|| std::env::var("HF_TOKEN").ok())
            .flatten()
    })
}

fn run(
    db: &Path,
    selection: Selection,
    cutoff: &str,
    endowment: Option<&str>,
    output: Option<&Path>,
) -> Result<()> {
    let assumptions = Assumptions {
        endowment_override: endowment.map(parse_endowment).transpose()?,
    };
    let report = Run::new(preview(db, &selection, cutoff)?.inputs, assumptions)?;
    if let Some(path) = output {
        export::write(&report, path)?;
    }
    print_json(&report)
}

fn monitor(db: &Path, command: MonitorCommand) -> Result<()> {
    match command {
        MonitorCommand::Status { feed, cutoff } => {
            let cutoff = cutoff
                .as_deref()
                .map(parse_cutoff)
                .transpose()?
                .unwrap_or_else(Utc::now);
            print_json(&monitoring::views(
                db,
                if feed.is_some() {
                    feed.as_slice()
                } else {
                    &Feed::ALL
                },
                cutoff,
            )?)
        }
        MonitorCommand::Refresh { feed } => print_json(&monitoring::refresh(
            db,
            if feed.is_some() {
                feed.as_slice()
            } else {
                &Feed::ALL
            },
        )?),
        MonitorCommand::Threshold {
            feed,
            above,
            below,
            clear,
        } => {
            let rule = monitoring::threshold_rule(above, below, clear)?;
            monitoring::set_threshold(db, feed, rule)?;
            print_json(&monitoring::views(db, &[feed], Utc::now())?)
        }
        MonitorCommand::Schedule {
            feed,
            every_hours,
            off,
        } => {
            let hours = monitoring::schedule_interval(every_hours, off)?;
            monitoring::set_schedule(db, feed, hours)?;
            print_json(&monitoring::views(db, &[feed], Utc::now())?)
        }
    }
}

fn print_json(value: &impl Serialize) -> Result<()> {
    let mut stdout = io::stdout().lock();
    serde_json::to_writer_pretty(&mut stdout, value)?;
    stdout.write_all(b"\n")?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn launch(db: PathBuf) -> Result<()> {
    desktop::launch(db)
}

#[cfg(not(target_os = "macos"))]
fn launch(_: PathBuf) -> Result<()> {
    anyhow::bail!("The native app requires macOS. Use --help for CLI commands.")
}

#[derive(Subcommand)]
enum ForecastStudyCommand {
    /// Collect the official releases or fit three selected workbooks.
    Run {
        /// Original workbooks. Give production, housing, then payrolls.
        #[arg(long, num_args = 3, value_names = ["PRODUCTION", "HOUSING", "PAYROLLS"])]
        workbooks: Vec<PathBuf>,
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Verify and reproduce the saved study offline.
    Replay { report: PathBuf },
}

fn forecast_study(command: ForecastStudyCommand) -> Result<()> {
    match command {
        ForecastStudyCommand::Run { workbooks, output } => {
            let report = outlook::fit(&workbooks, |done, label| eprintln!("{done}/3 · {label}"))?;
            if let Some(path) = output {
                export::write_json(&report, &path)?;
                print_json(
                    &serde_json::json!({"saved": true, "recipe": report.recipe, "input_sha256": report.input_sha256}),
                )
            } else {
                print_json(&report)
            }
        }
        ForecastStudyCommand::Replay { report } => print_json(&outlook::replay(&report)?),
    }
}

fn liquidity_command(command: LiquidityCommand) -> Result<()> {
    use beacon_core::liquidity::{Market, Selection};
    match command {
        LiquidityCommand::Fit {
            from,
            through,
            market,
            include_us_repo_balances,
            use_available_markets,
            output,
        } => {
            let markets = if market.is_empty() {
                vec![Market::Us, Market::EuroArea]
            } else {
                market.into_iter().map(Market::from).collect()
            };
            let selection = Selection {
                from,
                through: through.unwrap_or_else(liquidity::yesterday),
                markets,
            };
            let (report, issues) = liquidity::fit(
                selection,
                include_us_repo_balances,
                use_available_markets,
                |done, total, label| eprintln!("{done}/{total} · {label}"),
            )?;
            for issue in &issues {
                eprintln!("{issue}");
            }
            if let Some(path) = output {
                export::write_json(&report, &path)?;
                let mut receipt = serde_json::json!({"saved": true, "input_sha256": report.input_sha256, "recipe": report.recipe});
                if let Some(requested) = &report.input.requested_coverage {
                    receipt["requested_coverage"] = serde_json::to_value(requested)?;
                    receipt["selection"] = serde_json::to_value(&report.input.selection)?;
                    receipt["source_issues"] = serde_json::to_value(issues)?;
                }
                print_json(&receipt)
            } else {
                print_json(&report)
            }
        }
        LiquidityCommand::Replay { result } => print_json(&liquidity::replay(&result)?),
        LiquidityCommand::Explain {
            result,
            market,
            day,
        } => {
            let report = liquidity::replay(&result)?;
            print_json(&beacon_core::liquidity::explain(
                &report.input,
                market.into(),
                day,
            )?)
        }
        LiquidityCommand::Shock {
            result,
            market,
            day,
            widening_bps,
            volume_drop_percent,
            all_three,
        } => {
            use beacon_core::liquidity::shock::{Duration, Settings};
            print_json(&liquidity::shock(
                &result,
                Settings {
                    market: market.into(),
                    day,
                    widening_bps,
                    volume_drop_percent,
                    duration: if all_three {
                        Duration::AllThree
                    } else {
                        Duration::LastSession
                    },
                },
            )?)
        }
        LiquidityCommand::CompareWeekly {
            report,
            fed_borrowing: archive,
            output,
        } => {
            let funding = liquidity::replay(&report)?.input;
            let borrowing = fed_borrowing::open(&archive)?;
            let review = beacon_core::liquidity::weekly::Report::run(
                beacon_core::liquidity::weekly::Input { funding, borrowing },
            )?;
            if let Some(path) = output {
                export::write_json(&review, &path)?;
                print_json(&serde_json::json!({
                    "recipe": review.recipe,
                    "input_sha256": review.input_sha256,
                    "market_input_sha256": review.market_input_sha256,
                    "borrowing_input_sha256": review.borrowing_input_sha256,
                    "scored": review.weeks.len(),
                    "unavailable": review.unavailable,
                    "periods": review.periods,
                    "episodes": review.episodes,
                }))
            } else {
                print_json(&review)
            }
        }
        LiquidityCommand::ReplayWeekly { result } => {
            print_json(&liquidity::replay_weekly(&result)?)
        }
    }
}

fn fed_borrowing_command(command: FedBorrowingCommand) -> Result<()> {
    use beacon_core::primary_credit::Clock;

    let history = |path: Option<PathBuf>| -> Result<_> {
        Ok(path
            .as_deref()
            .map(fed_borrowing::open)
            .transpose()?
            .unwrap_or_default())
    };
    let (archive, output) = match command {
        FedBorrowingCommand::Sample { output } => {
            (fed_borrowing::sample(Default::default())?, output)
        }
        FedBorrowingCommand::Collect {
            release,
            archive,
            output,
        } => (fed_borrowing::collect(history(archive)?, &release)?, output),
        FedBorrowingCommand::CollectRange {
            from,
            through,
            archive,
            output,
        } => {
            let (archive, collection) =
                fed_borrowing::collect_range(history(archive)?, from, through, |done, total| {
                    if done.is_multiple_of(25) || done == total {
                        eprintln!("{done}/{total} · Checking dated Fed releases");
                    }
                })?;
            export::write_json(&archive, &output)?;
            return print_json(&serde_json::json!({
                "releases": archive.releases.len(),
                "input_sha256": archive.input_sha256,
                "collection": collection,
            }));
        }
        FedBorrowingCommand::Import {
            html,
            archive,
            output,
        } => (fed_borrowing::import(history(archive)?, &html)?, output),
        FedBorrowingCommand::Inspect {
            archive,
            cutoff,
            local_receipt,
        } => {
            let clock = if local_receipt {
                Clock::Local
            } else {
                Clock::Public
            };
            return print_json(
                &fed_borrowing::open(&archive)?.as_of(parse_cutoff(&cutoff)?, clock)?,
            );
        }
    };
    export::write_json(&archive, &output)?;
    print_json(&serde_json::json!({
        "releases": archive.releases.len(),
        "input_sha256": archive.input_sha256
    }))
}
