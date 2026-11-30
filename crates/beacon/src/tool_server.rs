use std::sync::Arc;

use anyhow::Result;
use rmcp::handler::server::{router::tool::ToolRouter, wrapper::Parameters};
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::{
    ErrorData, ServerHandler, ServiceExt, tool, tool_handler, tool_router, transport::stdio,
};
use serde_json::Value;
use tokio::sync::Semaphore;

use crate::model_tools::{ClearingArgs, SalesArgs, Tools};

#[derive(Clone)]
struct Server {
    tools: Tools,
    calculation: Arc<Semaphore>,
    tool_router: ToolRouter<Self>,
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
            tool_router: Server::tool_router(),
        };
        server.serve(stdio()).await?.waiting().await?;
        Ok(())
    })
}

#[tool_router]
impl Server {
    #[tool(description = "List up to 100 datasets in the workspace chosen for this connection.")]
    async fn list_datasets(&self) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.list_datasets()).await
    }

    #[tool(
        description = "Check what was known at a date and whether a certified clearing network was available."
    )]
    async fn inspect_cutoff(
        &self,
        Parameters(args): Parameters<ClearingArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.inspect(args)).await
    }

    #[tool(
        description = "Run BEACON clearing. Return payments, unpaid obligations, defaults and the remaining solver error."
    )]
    async fn run_clearing(
        &self,
        Parameters(args): Parameters<ClearingArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.clear(args)).await
    }

    #[tool(
        description = "Fit price impact and compare errors on later sales. Use the sample or the sale history selected for this connection."
    )]
    async fn fit_sale_impact(
        &self,
        Parameters(args): Parameters<SalesArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.calculate(|tools| tools.fit_impact(args)).await
    }

    #[tool(
        description = "Fit price impact and use it in a BEACON fire sale. Return the outcome and shortfall with and without price impact."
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
