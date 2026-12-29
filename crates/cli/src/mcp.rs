//! `hallkeep mcp`: the tools of `hallkeep_mcp`, asked of a Hallkeep elsewhere with a key.

use std::sync::Arc;

use hallkeep_mcp::{Answer, Asks, Method, NotDone};
use serde_json::Value;

use crate::problem::{Exit, Problem};
use crate::server::{Ask, Server};

#[derive(Clone)]
struct WithKey(Arc<Server>);

impl Asks for WithKey {
    async fn me(&self) -> Result<Value, NotDone> {
        let met = self.0.met_again().await;
        met.map(|server| server.me).map_err(not_done)
    }

    async fn send(&self, ask: hallkeep_mcp::Ask) -> Result<Answer, NotDone> {
        let path: Vec<_> = ask.path.iter().map(String::as_str).collect();
        let sent = match ask.method {
            Method::Get => Ask::get(&path),
            Method::Post => Ask::post(&path, ask.body.unwrap_or_default()),
            Method::Put => Ask::put(&path, ask.body.unwrap_or_default()),
            Method::Delete => Ask::delete(&path),
        };
        let query = ask.query.into_iter();
        let sent = query.fold(sent, |sent, (name, value)| sent.with(name, Some(value)));
        let sent = sent.keeping_marks();
        // What it says beside an answer is about this one.
        let server = self.0.anew();
        let said = server.ask(sent).await.map_err(not_done)?;
        let warning = server.warning().map(str::to_owned);
        Ok(Answer { said, warning })
    }
}

fn not_done(problem: Problem) -> NotDone {
    let waits = problem.exit == Exit::Waits;
    let said = problem.into_sent();
    if waits {
        NotDone::Waits(said)
    } else {
        NotDone::Refused(said)
    }
}

/// Until the agent's program closes standard input. Standard output is for the protocol alone.
pub async fn run(server: Server) -> Result<(), Problem> {
    let ended = hallkeep_mcp::over_stdio(WithKey(Arc::new(server))).await;
    ended.map_err(|error| {
        Problem::new(
            Exit::Failed,
            "mcp_ended",
            format!("The program that started this did not speak MCP to the end: {error}."),
            "This command is for a program that speaks the Model Context Protocol to start. Enter it in that program's settings.",
        )
    })
}
