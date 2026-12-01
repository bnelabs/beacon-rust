use std::sync::Arc;

use anyhow::Result;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::{
    ErrorData, ServerHandler, ServiceExt, tool, tool_handler, tool_router, transport::stdio,
};
use serde_json::Value;
use tokio::sync::Semaphore;

use crate::model_tools::{
    self, ClearingArgs, CompareWeeklyLiquidity, FitLiquidity, ForecastStudyArgs,
    InspectBankFailures, InspectFedBorrowing, InspectFeed, InspectGdpHistory, InspectLiquidity,
    InspectSource, ModelArgs, PortfolioArgs, RefreshFeed, RefreshSource, SalesArgs,
    SavedMonthlyForecast, ScenarioArgs, ScenarioReplayArgs, ScheduleFeed, TestFundingShock,
    ThresholdFeed, Tools,
};

#[derive(Clone)]
struct Server {
    tools: Tools,
    calculation: Arc<Semaphore>,
}

pub(crate) fn catalogue() -> Vec<Tool> {
    // Direct inference requests use the bounded calculation tools. Monitoring is a separate MCP grant.
    Server::tool_router()
        .list_all()
        .into_iter()
        .filter(|tool| {
            !tool.name.starts_with("monitor_")
                && !tool.name.ends_with("_liquidity")
                && tool.name != "test_funding_shock"
        })
        .collect()
}

pub(crate) fn serve(tools: Tools) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(2)
        .build()?;
    runtime.block_on(async {
        let server = Server {
            tools,
            calculation: Arc::new(Semaphore::new(1)),
        };
        server.serve(stdio()).await?.waiting().await?;
        Ok(())
    })
}

#[tool_router]
impl Server {
    #[tool(
        description = "Run a BEACON scenario offline. Choose a method and optional inline inputs, or use one explicitly selected case file. Returns the result summary, units, evidence and checksums.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn run_scenario(
        &self,
        Parameters(args): Parameters<ScenarioArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.run_scenario(args)).await
    }

    #[tool(
        description = "Replay an explicitly supplied exported BEACON scenario report offline. Return its verified summary and report checksum.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn verify_scenario(
        &self,
        Parameters(args): Parameters<ScenarioReplayArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|_| model_tools::verify_scenario(args)).await
    }

    #[tool(
        description = "Fit a monthly tree forecast offline from an explicitly supplied input JSON object.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn fit_monthly_forecast(
        &self,
        Parameters(args): Parameters<ForecastStudyArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|_| model_tools::fit_monthly_forecast(args))
            .await
    }

    #[tool(
        description = "Fit and compare a monthly forecast from selected saved source IDs in the authorized local monitoring workspace.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn monitor_fit_monthly_forecast(
        &self,
        Parameters(args): Parameters<SavedMonthlyForecast>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.fit_saved_monthly_forecast(args))
            .await
    }

    #[tool(
        description = "Fit the archived three-indicator forecast study from explicitly supplied prepared inputs and return the matched coverage, errors and receipts.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn fit_forecast_study(
        &self,
        Parameters(args): Parameters<ForecastStudyArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|_| model_tools::fit_forecast_study(args))
            .await
    }

    #[tool(
        description = "Compare holdings offline, measure overlap and check a concentration threshold. Uses the public EBA study or a portfolio file explicitly selected for this connection.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn run_portfolio_overlap(
        &self,
        Parameters(args): Parameters<PortfolioArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.portfolio(args)).await
    }

    #[tool(
        description = "Inspect official US output and income estimates for a quarter at a cutoff in the authorized monitoring workspace.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn monitor_gdp_history(
        &self,
        Parameters(args): Parameters<InspectGdpHistory>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.inspect_gdp_history(args))
            .await
    }

    #[tool(
        description = "Refresh the official BEA GDP and GDI workbook. Requires permission to change monitoring.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = true
        )
    )]
    async fn monitor_refresh_gdp_history(&self) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.refresh_gdp_history()).await
    }

    #[tool(
        description = "Read dated FDIC closures from the authorized monitoring workspace. Returns a page of records and the edition receipt.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn monitor_bank_failures(
        &self,
        Parameters(args): Parameters<InspectBankFailures>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.inspect_bank_failures(args))
            .await
    }

    #[tool(
        description = "Refresh both official FDIC closure sources. Requires permission to change monitoring.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = true
        )
    )]
    async fn monitor_refresh_bank_failures(&self) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.refresh_bank_failures()).await
    }

    #[tool(
        description = "List the official monitoring series and their published units, freshness windows and IDs.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn monitor_list(&self) -> Result<CallToolResult, ErrorData> {
        Ok(CallToolResult::structured(model_tools::list_monitoring()))
    }

    #[tool(
        description = "List user-approved sources in the authorized local monitoring workspace.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn monitor_list_sources(&self) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.list_custom_sources()).await
    }

    #[tool(
        description = "Inspect a saved custom source at a UTC cutoff. Uses the authorized local monitoring workspace.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn monitor_source_as_of(
        &self,
        Parameters(args): Parameters<InspectSource>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.inspect_custom_source(args))
            .await
    }

    #[tool(
        description = "Refresh a previously approved custom source by ID. This uses its saved settings and the monitoring changes grant.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = true
        )
    )]
    async fn monitor_refresh_source(
        &self,
        Parameters(args): Parameters<RefreshSource>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.refresh_custom_source(args))
            .await
    }

    #[tool(
        description = "Read a feed's cached observations, freshness, alert history and evidence at a cutoff in the authorized monitoring workspace.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn monitor_inspect(
        &self,
        Parameters(args): Parameters<InspectFeed>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.inspect_monitoring(args)).await
    }

    #[tool(
        description = "Fetch and certify one feed from its official provider. Requires permission to change monitoring.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = true
        )
    )]
    async fn monitor_refresh(
        &self,
        Parameters(args): Parameters<RefreshFeed>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.refresh_monitoring(args)).await
    }

    #[tool(
        description = "Set or turn off a feed's automatic refresh while its workspace is open. Requires permission to change monitoring.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn monitor_schedule(
        &self,
        Parameters(args): Parameters<ScheduleFeed>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.schedule_monitoring(args))
            .await
    }

    #[tool(
        description = "Set or clear a threshold in a feed's published units. Requires permission to change monitoring.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn monitor_threshold(
        &self,
        Parameters(args): Parameters<ThresholdFeed>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.threshold_monitoring(args))
            .await
    }

    #[tool(
        description = "List up to 100 datasets in the workspace chosen for this connection.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_datasets(&self) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.list_datasets()).await
    }

    #[tool(
        description = "Check what was known at a date and whether a certified clearing network was available.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn inspect_cutoff(
        &self,
        Parameters(args): Parameters<ClearingArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.inspect(args)).await
    }

    #[tool(
        description = "Run BEACON clearing. Return payments, unpaid obligations, defaults and the remaining solver error.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn run_clearing(
        &self,
        Parameters(args): Parameters<ClearingArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.clear(args)).await
    }

    #[tool(
        description = "Read BEACON model cards, including which models can be fitted, their training data, evaluation, hardware and limits.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn describe_models(
        &self,
        Parameters(args): Parameters<ModelArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|_| model_tools::describe_models(args)).await
    }

    #[tool(
        description = "Collect official overnight funding data, train on earlier sessions, and check later dates. Requires public funding permission. Returns coverage, historical checks, and an optional trading date.",
        annotations(read_only_hint = true, open_world_hint = true)
    )]
    async fn fit_liquidity(
        &self,
        Parameters(args): Parameters<FitLiquidity>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.fit_liquidity(args)).await
    }

    #[tool(
        description = "Verify the selected saved liquidity report offline. Inspect coverage, historical checks and an optional trading date.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn replay_liquidity(
        &self,
        Parameters(args): Parameters<InspectLiquidity>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.replay_liquidity(args)).await
    }

    #[tool(
        description = "Re-score a historical trading date after increasing the borrowing premium and reducing trading volume. Uses the saved funding report selected at launch, fixes the forest and its alert level, and returns separate and combined scores.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn test_funding_shock(
        &self,
        Parameters(args): Parameters<TestFundingShock>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.test_funding_shock(args)).await
    }

    #[tool(
        description = "Compare four weekly US funding methods offline. Uses a funding report and Fed borrowing archive selected when starting the connection. Optionally inspect a Wednesday.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn compare_weekly_liquidity(
        &self,
        Parameters(args): Parameters<CompareWeeklyLiquidity>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.compare_weekly_liquidity(args))
            .await
    }

    #[tool(
        description = "Inspect what Wednesday Fed primary credit balance was available at a chosen date or UTC time. Uses the March 2023 public releases or an archive selected for this connection.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn inspect_fed_borrowing(
        &self,
        Parameters(args): Parameters<InspectFedBorrowing>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.inspect_fed_borrowing(args))
            .await
    }

    #[tool(
        description = "Fit price impact and compare errors on later sales. Use the sample or the sale history selected for this connection.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn fit_sale_impact(
        &self,
        Parameters(args): Parameters<SalesArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.fit_impact(args)).await
    }

    #[tool(
        description = "Fit price impact and use it in a BEACON fire sale. Return the outcome and shortfall with and without price impact.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn run_fitted_fire_sale(
        &self,
        Parameters(args): Parameters<SalesArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.run_fitted_sale(args)).await
    }
}

impl Server {
    async fn calculate(
        &self,
        work: impl FnOnce(Tools) -> Result<Value> + Send + 'static,
    ) -> Result<CallToolResult, ErrorData> {
        let Ok(permit) = self.calculation.clone().try_acquire_owned() else {
            return Ok(CallToolResult::error(vec![ContentBlock::text(
                "BEACON is running another calculation. Try again when it finishes.",
            )]));
        };
        let tools = self.tools.clone();
        let result = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work(tools)
        })
        .await
        .map_err(|_| ErrorData::internal_error("The local BEACON calculation stopped.", None))?;
        Ok(match result {
            Ok(result) => CallToolResult::structured(result),
            Err(error) => CallToolResult::error(vec![ContentBlock::text(error.to_string())]),
        })
    }
}

#[tool_handler]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("beacon-rust", env!("CARGO_PKG_VERSION")).with_title("BEACON"))
            .with_instructions("Run local BEACON risk calculations. The connection returns summaries of calculations and their input digests.")
    }
}
