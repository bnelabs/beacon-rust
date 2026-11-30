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

use crate::model_tools::{self, ClearingArgs, ModelArgs, SalesArgs, Tools};

#[derive(Clone)]
struct Server {
    tools: Tools,
    calculation: Arc<Semaphore>,
}

pub(crate) fn catalogue() -> Vec<Tool> {
    Server::tool_router().list_all()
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
