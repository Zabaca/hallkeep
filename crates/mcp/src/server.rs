//! What the protocol asks of a server: who this is, which tools there are, and calling one.

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ErrorCode,
    Implementation, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig,
    Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde_json::Value;

use crate::asks::{Asks, NotDone};
use crate::tools::{INSTRUCTIONS, Job, mistake, waits};

#[derive(Clone)]
pub(crate) struct Tools<A> {
    pub(crate) asks: A,
}

impl<A: Asks> ServerHandler for Tools<A> {
    fn get_info(&self) -> ServerConfig {
        let who = Implementation::new("hallkeep", env!("CARGO_PKG_VERSION")).with_title("Hallkeep");
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(who)
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = Job::ALL.into_iter().map(Job::tool).collect();
        Ok(ListToolsResult::with_all_items(tools))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        Job::from_name(name).map(Job::tool)
    }

    async fn call_tool(
        &self,
        call: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let Some(job) = Job::from_name(&call.name) else {
            let all: Vec<_> = Job::ALL.into_iter().map(Job::name).collect();
            let says = format!("There is no such tool. There are {}.", all.join(", "));
            return Err(ErrorData::new(ErrorCode::INVALID_PARAMS, says, None));
        };
        let done = job.run(&self.asks, call.arguments.unwrap_or_default());
        Ok(match done.await {
            Ok(done) => answer(done, false),
            // It is no mistake, and a model that takes it for one tries another way.
            Err(NotDone::Waits(said)) => answer(waits(&said), false),
            Err(NotDone::Refused(said)) => answer(mistake(&said), true),
        }
        .into())
    }
}

/// The same twice: as an object for programs, and as text for those that show a model text only.
fn answer(said: Value, is_mistake: bool) -> CallToolResult {
    let text = vec![ContentBlock::text(format!("{said:#}"))];
    let mut answer = if is_mistake {
        CallToolResult::error(text)
    } else {
        CallToolResult::success(text)
    };
    answer.structured_content = Some(said);
    answer
}

/// Speaks over standard input and output until the other side closes them. Nothing else may be written
/// to standard output meanwhile.
pub async fn over_stdio<A: Asks>(asks: A) -> Result<(), String> {
    let (input, output) = rmcp::transport::io::stdio();
    let running = Tools { asks }.serve((input, output)).await;
    let running = running.map_err(|error| error.to_string())?;
    running.waiting().await.map_err(|error| error.to_string())?;
    Ok(())
}
