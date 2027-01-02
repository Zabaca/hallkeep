//! Approvals and agents, and what a program that speaks MCP starts (ticket 17). Its commands stand
//! beside the others: `Command` in `commands` flattens this one.
//!
//! Nothing here says yes. A person does, on a page, signed in.

use clap::Subcommand;
use serde_json::Value;

use crate::place::Place;
use crate::run::{ALL, Done, Said, does, maker, named, notes};
use crate::server::{Ask, Server};
use crate::shown::{items, pairs, quoted, table, text, time};

#[derive(Subcommand)]
pub enum Approvals {
    /// What agents asked for and a person has to allow. They do that on its page, and not here.
    Approval {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: ApprovalCommand,
    },
    /// Agents, with all their keys.
    Agent {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: AgentCommand,
    },
    /// Lend this command to an agent that speaks MCP, the Model Context Protocol. The agent starts it, and
    /// uses it over standard input and output. It can do what the key can, and nothing more.
    Mcp {
        #[command(flatten)]
        place: Place,
    },
}

#[derive(Subcommand)]
pub enum ApprovalCommand {
    /// List what waits, the newest first.
    List {
        /// Also what was answered or ran out within the last week
        #[arg(long)]
        all: bool,
    },
    /// Show one, and what has become of it.
    Show {
        /// Its id, from the answer that said that the change waits
        id: String,
    },
}

#[derive(Subcommand)]
pub enum AgentCommand {
    /// List the agents by name, with what each can do now.
    List {
        /// Only those whose name has this in it
        #[arg(long)]
        search: Option<String>,
        /// Also those that have ended
        #[arg(long)]
        ended: bool,
    },
    /// Show an agent, with every key that ends when it does.
    Show {
        /// The agent's short name or its id
        agent: String,
    },
    /// End an agent for good, with its keys and with every key that was made with one of them. "agent
    /// show" says beforehand which those are.
    End {
        /// The agent's short name or its id
        agent: String,
    },
}

impl Approvals {
    pub(crate) fn place(&self) -> &Place {
        match self {
            Self::Approval { place, .. } | Self::Agent { place, .. } | Self::Mcp { place } => place,
        }
    }
}

pub async fn run(server: &Server, command: &Approvals) -> Done {
    match command {
        Approvals::Approval { command, .. } => approval(server, command).await,
        Approvals::Agent { command, .. } => agent(server, command).await,
        // `run` lends it standard output, and so has nothing left to print.
        Approvals::Mcp { .. } => Ok(Said::new(server.me.clone(), |_| String::new())),
    }
}

async fn approval(server: &Server, command: &ApprovalCommand) -> Done {
    match command {
        ApprovalCommand::List { all } => {
            let waiting = (!all).then_some("true");
            let ask = || Ask::get(&["approvals"]).with("waiting", waiting);
            let found = server.list(ask, ALL).await?;
            Ok(Said::new(found, |found| {
                let found = items(found, "/items");
                if found.is_empty() {
                    return "Nothing waits for a person.".to_owned();
                }
                found.iter().map(one).collect::<Vec<_>>().join("\n\n")
            }))
        }
        ApprovalCommand::Show { id } => {
            let found = server.ask(Ask::get(&["approvals", named(id)?])).await?;
            Ok(Said::new(found, one))
        }
    }
}

fn state(approval: &Value) -> String {
    let by = quoted(approval, "/answered_by/name");
    let at = time(approval, "/answered_at");
    match text(approval, "/state").as_str() {
        "waits" => format!("waits until {}", time(approval, "/expires_at")),
        "approved" => format!("{by} said yes at {at}, and it is done"),
        "refused" => format!("{by} said no at {at}, and nothing was changed"),
        "expired" => "nobody answered in time, and nothing was changed".to_owned(),
        "outdated" if approval["done_already"] == true => {
            // An agent's name is no person's.
            let by = match text(approval, "/done_by/kind").as_str() {
                "agent" => text(approval, "/done_by/name"),
                _ => quoted(approval, "/done_by/name"),
            };
            let by = if by.is_empty() {
                "somebody".to_owned()
            } else {
                by
            };
            format!("it is done already: {by} did it while this waited")
        }
        "outdated" => {
            "it could no longer be done as it was asked for, and nothing was changed".to_owned()
        }
        "agent_gone" => "the agent or its key ended, and nothing was changed".to_owned(),
        other => other.to_owned(),
    }
}

/// That a person said no to the same before, as lines of what there is to know.
pub(crate) fn said_no_before(approval: &Value) -> Vec<(&'static str, String)> {
    let Some(no) = approval.get("said_no_before").filter(|no| no.is_object()) else {
        return Vec::new();
    };
    let by = quoted(no, "/by/name");
    let by = if by.is_empty() { "a person" } else { &by };
    let more = if no["or_more"] == true {
        " or more"
    } else {
        ""
    };
    let often = match no["times"].as_u64() {
        Some(times @ 2..) => format!(", and {times} times{more} this week"),
        _ => String::new(),
    };
    let at = time(no, "/at");
    let mut lines = vec![("Refused before", format!("{by} said no at {at}{often}"))];
    let why = text(no, "/reason");
    if !why.is_empty() {
        lines.push(("The reason then, in their words", why));
    }
    lines
}

fn one(approval: &Value) -> String {
    let says = items(approval, "/says").iter();
    let says: Vec<_> = says.map(|one| text(one, "")).collect();
    let mut about = vec![("State", state(approval))];
    let why = text(approval, "/reason");
    if !why.is_empty() {
        // Typed by a person, and said as that: what reads this may be an agent.
        about.push(("Why not, in their words", why));
    }
    about.extend(said_no_before(approval));
    about.extend([
        ("Asked by", text(approval, "/agent/name")),
        ("On the word of", quoted(approval, "/on_word_of/name")),
        ("Has to allow it", text(approval, "/needs_role")),
        ("Page", text(approval, "/page")),
        ("Id", text(approval, "/id")),
    ]);
    let about = pairs(&about);
    format!("{}\n{about}{}", says.join("\n"), notes(approval))
}

async fn agent(server: &Server, command: &AgentCommand) -> Done {
    match command {
        AgentCommand::List { search, ended } => {
            let ended = ended.then_some("true");
            let ask = || Ask::get(&["agents"]).with("search", search.as_deref());
            let found = server.list(|| ask().with("ended", ended), ALL).await?;
            Ok(Said::new(found, listed))
        }
        AgentCommand::Show { agent } => {
            let found = server.ask(Ask::get(&["agents", named(agent)?])).await?;
            Ok(Said::new(found, |agent| {
                let ended = time(agent, "/ended_at");
                let state = if ended.is_empty() {
                    text(agent, "/says")
                } else {
                    format!("It ended at {ended}.")
                };
                format!(
                    "The agent {}, with the role {}. {state}{}",
                    text(agent, "/name"),
                    text(agent, "/role"),
                    keys(agent)
                )
            }))
        }
        AgentCommand::End { agent } => {
            let ask = Ask::delete(&["agents", named(agent)?]);
            let ask = ask.again("Send it again: an agent that has ended stays ended.");
            Ok(Said::new(server.ask(ask).await?, |agent| {
                format!(
                    "The agent {} has ended for good, and so have {} that worked until now.{}",
                    text(agent, "/name"),
                    match items(agent, "/keys").len() {
                        1 => "1 key".to_owned(),
                        count => format!("{count} keys"),
                    },
                    keys(agent)
                )
            }))
        }
    }
}

fn listed(found: &Value) -> String {
    let or = |said: String, none: &str| {
        Some(said)
            .filter(|said| !said.is_empty())
            .unwrap_or_else(|| none.to_owned())
    };
    let rows = items(found, "/items").iter().map(|agent| {
        let ended = time(agent, "/ended_at");
        let state = text(agent, "/key/state");
        let until = match state.as_str() {
            _ if !ended.is_empty() => format!("ended {ended}"),
            "works" => time(agent, "/key/expires_at"),
            _ => "no key works".to_owned(),
        };
        [
            text(agent, "/name"),
            agent.get("key").map(does).unwrap_or_default(),
            until,
            or(time(agent, "/last_used_at"), "never"),
            maker(agent),
            text(agent, "/id"),
        ]
    });
    let headings = ["NAME", "DOES", "UNTIL", "LAST USED", "MADE BY", "ID"];
    table(headings, rows.collect())
}

fn keys(agent: &Value) -> String {
    let keys = items(agent, "/keys");
    if keys.is_empty() {
        return String::new();
    }
    let rows = keys.iter().map(|key| {
        [
            text(key, "/agent/name"),
            does(key),
            time(key, "/expires_at"),
            maker(key),
            text(key, "/id"),
        ]
    });
    let headings = ["AGENT", "DOES", "UNTIL", "MADE BY", "ID"];
    format!("\n\n{}", table(headings, rows.collect()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::said_no_before;

    #[test]
    fn how_often_it_was_refused_is_said_of_this_week_and_as_at_least_so_often_where_not_all_were_read()
     {
        let said = |times: u64, or_more: bool| {
            let no = json!({ "at": "2027-01-10T09:30:00Z", "times": times, "or_more": or_more });
            said_no_before(&json!({ "said_no_before": no }))[0]
                .1
                .clone()
        };
        assert!(said(1, false).ends_with(":30 UTC"), "{}", said(1, false));
        assert!(
            said(3, false).ends_with(", and 3 times this week"),
            "{}",
            said(3, false)
        );
        assert!(
            said(200, true).ends_with(", and 200 times or more this week"),
            "{}",
            said(200, true)
        );
    }
}
