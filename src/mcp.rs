//! `tt mcp`: the agent time-logging tools over MCP on stdio. Each tool mirrors one
//! `tt agent` subcommand and calls the same operation in [`crate::agent`], so the CLI
//! and the server cannot drift. **stdout carries protocol frames only**: print
//! nothing to it, and send diagnostics to stderr.

mod params;
mod results;
#[cfg(test)]
mod tests;

use std::sync::Mutex;

use anyhow::Result;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, Implementation, ServerCapabilities, ServerConfig};
use rmcp::{ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use serde_json::json;

use crate::agent::close::{Close, end_mark};
use crate::agent::operations;
use crate::agent::outcome::Stop;
use crate::agent::phase_name;
use crate::storage;
use params::{DismissParams, EndParams, MarkParams, OpenMarksParams, ResolveParams};
use results::{begin_json, ended_json, marks_json, recorded_json, respond};

/// Run the server until the client closes stdin.
pub fn run() -> Result<()> {
    // The only async code in `tt`: the rest of the CLI stays synchronous.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let served = runtime.block_on(async {
        let service = TtServer::new().serve(rmcp::transport::stdio()).await?;
        service.waiting().await?;
        anyhow::Ok(())
    });
    // An operation that began must finish: its entry may be half written otherwise.
    drop(
        ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(|held| held.into_inner()),
    );
    // A read of stdin cannot be cancelled; do not wait for it.
    runtime.shutdown_background();
    served
}

/// One operation at a time, as when the CLI ran them one by one.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// Run a core operation off the async thread, so a held store lock cannot stop the
/// server reading stdin. The operations are serialised: they were never written to
/// run side by side in one process.
async fn blocking(
    operation: impl FnOnce() -> Result<serde_json::Value, Stop> + Send + 'static,
) -> CallToolResult {
    let joined = tokio::task::spawn_blocking(move || {
        let _turn = ONE_AT_A_TIME
            .lock()
            .unwrap_or_else(|held| held.into_inner());
        operation()
    })
    .await;
    respond(joined.unwrap_or_else(|failed| Err(Stop::from(failed))))
}

#[derive(Clone)]
pub struct TtServer {
    tool_router: ToolRouter<Self>,
}

impl TtServer {
    pub fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
        }
    }
}

#[tool_router]
impl TtServer {
    #[tool(
        description = "Open a time mark for a phase of work, before the work starts. Keeps the start of a mark already open."
    )]
    pub async fn agent_begin(&self, Parameters(params): Parameters<MarkParams>) -> CallToolResult {
        blocking(move || {
            params.with_mark(|mark| {
                let phase = phase_name(mark);
                Ok(begin_json(&phase, operations::begin_mark(mark)?))
            })
        })
        .await
    }

    #[tool(
        description = "Record one heartbeat for an open phase, to show the work goes on. Rejected when no mark is open."
    )]
    pub async fn agent_touch(&self, Parameters(params): Parameters<MarkParams>) -> CallToolResult {
        blocking(move || {
            params.with_mark(|mark| {
                operations::touch_mark(mark)?;
                Ok(json!({ "touched": phase_name(mark) }))
            })
        })
        .await
    }

    #[tool(
        description = "Close a marked phase and log one entry for it, measured to the last heartbeat. A silence in the heartbeats refuses the close with refused=gap. Then call again with full=true or trim=true, or give the real minutes."
    )]
    pub async fn agent_end(&self, Parameters(params): Parameters<EndParams>) -> CallToolResult {
        blocking(move || end_phase(params)).await
    }

    #[tool(description = "Drop a phase's mark and heartbeats without logging anything.")]
    pub async fn agent_cancel(&self, Parameters(params): Parameters<MarkParams>) -> CallToolResult {
        blocking(move || {
            params.with_mark(|mark| {
                operations::cancel_mark(mark)?;
                Ok(json!({ "cancelled": phase_name(mark) }))
            })
        })
        .await
    }

    #[tool(
        description = "Log one entry that covers an unaccounted audit row exactly. The row was real work. The project comes from the row."
    )]
    pub async fn agent_resolve(
        &self,
        Parameters(params): Parameters<ResolveParams>,
    ) -> CallToolResult {
        blocking(move || resolve_row(params)).await
    }

    #[tool(
        description = "Record that a stretch of one session's clock time was not work, so the audit stops reporting it. Logs no time."
    )]
    pub async fn agent_dismiss(
        &self,
        Parameters(params): Parameters<DismissParams>,
    ) -> CallToolResult {
        blocking(move || dismiss_span(params)).await
    }

    #[tool(
        description = "List the open marks, newest first: the data of `tt agent list`. All projects unless a project is given."
    )]
    pub async fn open_marks(
        &self,
        Parameters(params): Parameters<OpenMarksParams>,
    ) -> CallToolResult {
        blocking(move || {
            let leases = operations::open_leases_of(params.project.as_deref());
            Ok(marks_json(&leases))
        })
        .await
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for TtServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("tt", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "Time logging. Call agent_begin before a phase of work, agent_touch now and then, \
                 and agent_end when it is done. These tools do what the `tt agent` commands do.",
            )
    }
}

fn end_phase(params: EndParams) -> Result<serde_json::Value, Stop> {
    let EndParams {
        mark,
        summary,
        minutes,
        full,
        trim,
        session,
        data,
    } = params;
    if full && trim {
        return Err(Stop::bad_request(
            "tt: full and trim cannot be used together".to_string(),
        ));
    }
    // The CLI's own text, so one parser judges the minutes.
    let minutes = minutes.map(|minutes| minutes.to_string());
    storage::migrate_under_lock()?;
    mark.with_mark(|mark| {
        let ended = end_mark(
            mark,
            Close {
                summary: &summary,
                minutes: minutes.as_deref(),
                full,
                trim,
                session: session.as_deref(),
                data: data.map(serde_json::Value::Object),
            },
        )?;
        Ok(ended_json(&ended))
    })
}

fn resolve_row(params: ResolveParams) -> Result<serde_json::Value, Stop> {
    storage::migrate_under_lock()?;
    let recorded = operations::resolve_row(
        &params.session,
        params.start,
        params.issue.as_str(),
        params.phase.as_str(),
        &params.summary,
    )?;
    Ok(json!({ "logged": recorded_json(&recorded) }))
}

fn dismiss_span(params: DismissParams) -> Result<serde_json::Value, Stop> {
    let project = params::project_or_default(params.project.as_deref())?;
    let span = params.span()?;
    operations::dismiss_span(&params.session, &project, &span, params.reason.as_deref())?;
    Ok(json!({
        "dismissed": {
            "project": project,
            "session": params.session,
            "start": params.start,
            "end": params.end,
        }
    }))
}
