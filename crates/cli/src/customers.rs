//! `hallkeep app customers`: an app's organization makes its customers and finds them again (ticket 42).

use clap::Subcommand;
use serde_json::{Value, json};

use crate::commands::Once;
use crate::run::{ALL, Done, Said, named, notes};
use crate::server::{Ask, Server};
use crate::shown::{flag, items, table, text, time};

#[derive(Subcommand)]
pub enum CustomerCommand {
    /// List the organizations that were made for an app and keep it open.
    List {
        /// The app's short name or its id
        app: String,
        /// Only the one that the app calls this
        #[arg(long, value_name = "TEXT")]
        their_id: Option<String>,
    },
    /// Make a new organization for an app, and invite who is to own it. An agent waits for a person's word.
    Add {
        /// The app's short name or its id
        app: String,
        /// What the organization is called
        #[arg(long)]
        title: String,
        /// The email address of who is to own it
        #[arg(long, value_name = "ADDRESS")]
        owner: String,
        /// What the app calls it, such as the id it has there
        #[arg(long, value_name = "TEXT")]
        their_id: Option<String>,
        /// The customer that had that id before, as the refusal says it
        #[arg(long, value_name = "CUSTOMER", requires = "their_id")]
        had_by: Option<String>,
        #[command(flatten)]
        once: Once,
    },
    /// Write down what the app calls a customer, or take that off.
    Change {
        /// The app's short name or its id
        app: String,
        /// The customer's id, from "hallkeep app customers list"
        customer: String,
        /// What the app calls it from now on
        #[arg(
            long,
            value_name = "TEXT",
            required_unless_present = "no_their_id",
            conflicts_with = "no_their_id"
        )]
        their_id: Option<String>,
        /// The app calls it nothing from now on
        #[arg(long)]
        no_their_id: bool,
        /// What the app calls it until now, when it calls it something
        #[arg(long, value_name = "ID")]
        in_place_of: Option<String>,
        /// The customer that had the new one before, as the refusal says it
        #[arg(long, value_name = "CUSTOMER")]
        had_by: Option<String>,
    },
    /// Let the app's own key make customers of it without asking anybody. An agent waits for a person's word.
    On {
        /// The app's short name or its id
        app: String,
    },
    /// Have every agent ask a person again before it makes a customer of the app.
    Off {
        /// The app's short name or its id
        app: String,
    },
}

fn said_on(is: &Value) -> String {
    let app = text(is, "/app/title");
    if flag(is, "/on") {
        format!(
            "The key of {app} makes its customers without asking. It has to be a key for this app alone, with the role admin."
        )
    } else {
        format!("Every agent asks a person before it makes a customer of {app}.")
    }
}

/// Whose the id was, which is sent only where it is said.
fn said_whose(body: &mut Value, had_by: Option<&str>) {
    if let (Some(had_by), Value::Object(body)) = (had_by, body) {
        body.insert("had_by".to_owned(), json!(had_by));
    }
}

pub(crate) async fn run(server: &Server, command: &CustomerCommand) -> Done {
    match command {
        CustomerCommand::On { app } => {
            let ask = Ask::post(&["apps", named(app)?, "customer-making"], json!({}));
            Ok(Said::new(server.ask(ask).await?, said_on))
        }
        CustomerCommand::Off { app } => {
            let ask = Ask::delete(&["apps", named(app)?, "customer-making"]);
            Ok(Said::new(server.ask(ask).await?, said_on))
        }
        CustomerCommand::List { app, their_id } => {
            let app = named(app)?;
            let customers =
                || Ask::get(&["apps", app, "customers"]).with("their_id", their_id.as_deref());
            let found = server.list(customers, ALL).await?;
            Ok(Said::new(found, |found| {
                let rows: Vec<_> = items(found, "/items")
                    .iter()
                    .map(|one| {
                        [
                            text(one, "/title"),
                            text(one, "/their_id"),
                            time(one, "/since"),
                            text(one, "/id"),
                        ]
                    })
                    .collect();
                if rows.is_empty() {
                    return "No organization that was made for the app has it open.".to_owned();
                }
                table(["ORGANIZATION", "THEIR ID", "SINCE", "ID"], rows)
            }))
        }
        CustomerCommand::Add {
            app,
            title,
            owner,
            their_id,
            had_by,
            once,
        } => {
            let mut body = json!({ "title": title, "owner": owner });
            if let (Some(their_id), Value::Object(body)) = (their_id, &mut body) {
                body.insert("their_id".to_owned(), json!(their_id));
            }
            said_whose(&mut body, had_by.as_deref());
            let ask = Ask::post(&["apps", named(app)?, "customers"], body);
            let ask = ask.once(once.idempotency_key.as_deref());
            Ok(Said::new(server.ask(ask).await?, |made| {
                let link = made.pointer("/link").and_then(Value::as_str);
                let link = link.map(|link| format!("\nThe owner's link: {link}"));
                format!(
                    "{} is made, with the id {}.{}{}",
                    text(made, "/title"),
                    text(made, "/id"),
                    link.unwrap_or_default(),
                    notes(made)
                )
            }))
        }
        CustomerCommand::Change {
            app,
            customer,
            their_id,
            no_their_id: _,
            in_place_of,
            had_by,
        } => {
            let path = ["apps", named(app)?, "customers", named(customer)?];
            let mut body = json!({ "their_id": their_id, "in_place_of": in_place_of });
            said_whose(&mut body, had_by.as_deref());
            let ask = Ask::patch(&path, body);
            Ok(Said::new(server.ask(ask).await?, |customer| {
                let theirs = customer.pointer("/their_id").and_then(Value::as_str);
                match theirs {
                    Some(theirs) => format!("The app calls {} {theirs}.", text(customer, "/title")),
                    None => format!("The app calls {} nothing.", text(customer, "/title")),
                }
            }))
        }
    }
}
