//! Answering who asked for access to an app (ticket 25b). Its commands stand beside the others: `Command` in
//! `commands` flattens this one. Nobody asks here: that is done on the page of whoever was turned away.

use clap::Subcommand;
use serde_json::{Value, json};

use crate::place::Place;
use crate::problem::Problem;
use crate::run::{ALL, Done, Said, named, person_id};
use crate::server::{Ask, Server};
use crate::shown::{flag, items, table, text, time};

#[derive(Subcommand)]
pub enum Asking {
    /// Who waits for access to an app, and the answer.
    AccessRequest {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: AccessRequestCommand,
    },
}

#[derive(Subcommand)]
pub enum AccessRequestCommand {
    /// List who waits, the first who asked first, with why in their own words. Go by the address: whoever joins
    /// types their own name.
    List {
        /// Only for this app: its short name or id
        #[arg(long)]
        app: Option<String>,
        /// Only what this person asked for: their email address or id
        #[arg(long)]
        person: Option<String>,
        /// Only who has an address at this domain, and at none below it
        #[arg(long)]
        domain: Option<String>,
    },
    /// Say yes, which gives them access.
    Accept {
        /// Its id, from "hallkeep access-request list"
        id: String,
        /// Give it to everyone in this group instead, which they have to be in: its short name or id
        #[arg(long)]
        group: Option<String>,
        /// What it makes them in the app: one of the roles from "hallkeep app-role list"
        #[arg(long)]
        role: Option<String>,
    },
    /// Say no. They can ask for the same app again after a week.
    Decline {
        /// Its id, from "hallkeep access-request list"
        #[arg(required_unless_present = "domain")]
        id: Option<String>,
        /// Say no to everyone who signed up by themselves with an address at this domain, and at none below it
        #[arg(long, conflicts_with = "id")]
        domain: Option<String>,
        /// Of those, only who asked for this app: its short name or id
        #[arg(long, requires = "domain")]
        app: Option<String>,
        /// One line that they read as it is written here
        #[arg(long, value_name = "WORDS")]
        reason: Option<String>,
    },
}

impl Asking {
    pub(crate) fn place(&self) -> &Place {
        let Self::AccessRequest { place, .. } = self;
        place
    }
}

pub async fn run(server: &Server, command: &Asking) -> Done {
    let Asking::AccessRequest { command, .. } = command;
    match command {
        AccessRequestCommand::List {
            app,
            person,
            domain,
        } => {
            let person = match person {
                Some(person) => Some(person_id(server, person).await?),
                None => None,
            };
            let ask = || {
                Ask::get(&["access-requests"])
                    .with("app", app.as_ref())
                    .with("person", person.as_ref())
                    .with("domain", domain.as_ref())
            };
            Ok(Said::new(server.list(ask, ALL).await?, waiting))
        }
        AccessRequestCommand::Accept { id, group, role } => {
            let mut body = json!({});
            if let Some(body) = body.as_object_mut() {
                body.extend(group.iter().map(|group| ("group".to_owned(), json!(group))));
                body.extend(role.iter().map(|role| ("role".to_owned(), json!(role))));
            }
            let ask = Ask::post(&["access-requests", named(id)?, "accept"], body);
            Ok(Said::new(server.ask(ask).await?, |access| {
                let group = text(access, "/group/title");
                let who = if group.is_empty() {
                    text(access, "/person/name")
                } else {
                    format!("Everyone in {group}")
                };
                format!("{who} can open {} now.", text(access, "/app/title"))
            }))
        }
        AccessRequestCommand::Decline {
            id,
            domain,
            app,
            reason,
        } => {
            let reason = reason.as_deref();
            let Some(id) = id else {
                return decline_all(server, domain.as_ref(), app.as_ref(), reason).await;
            };
            let request = decline(server, named(id)?, reason).await?;
            Ok(Said::new(request, |request| {
                format!(
                    "{} is told that the answer for {} is no, and not by whom.",
                    who(request),
                    text(request, "/app/title")
                )
            }))
        }
    }
}

async fn decline(server: &Server, id: &str, reason: Option<&str>) -> Result<Value, Problem> {
    let body = reason.map_or(json!({}), |reason| json!({ "reason": reason }));
    let path = ["access-requests", id, "decline"];
    server.ask(Ask::post(&path, body)).await
}

/// One by one, so that the log has each. Whoever was invited, or added by hand, stays in the list: a flood is of those
/// who came by themselves.
async fn decline_all(
    server: &Server,
    domain: Option<&String>,
    app: Option<&String>,
    reason: Option<&str>,
) -> Done {
    let ask = || {
        let ask = Ask::get(&["access-requests"]);
        ask.with("domain", domain).with("app", app)
    };
    let list = server.list(ask, ALL).await?;
    let mut said_no = Vec::new();
    let requests = items(&list, "/items").iter();
    for request in requests.filter(|one| flag(one, "/person/is_from_outside")) {
        match decline(server, &text(request, "/id"), reason).await {
            Ok(request) => said_no.push(request),
            // Somebody else has answered it meanwhile.
            Err(problem) if problem.code() == "access_request_not_found" => {}
            Err(problem) => return Err(problem),
        }
    }
    Ok(Said::new(
        json!({ "items": said_no }),
        |done| match items(done, "/items").len() {
            0 => "Nobody who signed up by themselves waits with an address there.".to_owned(),
            1 => "The answer is no for 1 request.".to_owned(),
            many => format!("The answer is no for {many} requests."),
        },
    ))
}

/// By name and address, since two can have the same name.
fn who(request: &Value) -> String {
    let (name, address) = (
        text(request, "/person/name"),
        text(request, "/person/address"),
    );
    format!("{name} ({address})")
}

fn waiting(list: &Value) -> String {
    let rows: Vec<_> = items(list, "/items")
        .iter()
        .map(|request| {
            let mut notes = Vec::new();
            if !flag(request, "/person/address_is_verified") {
                notes.push("address not shown to be theirs");
            }
            if flag(request, "/person/name_is_shared") {
                notes.push("somebody else has this name");
            }
            if flag(request, "/person/is_from_outside") {
                notes.push("signed up from outside");
            }
            [
                text(request, "/person/name"),
                text(request, "/person/address"),
                if notes.is_empty() {
                    "-".to_owned()
                } else {
                    notes.join(", ")
                },
                text(request, "/app/title"),
                time(request, "/created_at"),
                text(request, "/id"),
                text(request, "/why"),
            ]
        })
        .collect();
    if rows.is_empty() {
        return "Nobody waits for access.".to_owned();
    }
    table(
        ["PERSON", "ADDRESS", "NOTE", "APP", "ASKED", "ID", "WHY"],
        rows,
    )
}
