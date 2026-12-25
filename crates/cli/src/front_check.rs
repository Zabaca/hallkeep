//! Setting up front checks (ticket 15). Its commands stand beside
//! the others: `Command` in `commands` flattens this one.

use clap::Subcommand;
use serde_json::{Map, Value, json};

use crate::commands::{Once, Version};
use crate::place::Place;
use crate::problem::Problem;
use crate::run::{Done, Said, named, notes};
use crate::server::{Ask, Server};
use crate::shown::{flag, joined, pairs, text};

#[derive(Subcommand)]
pub enum FrontCheck {
    /// Close apps that know nothing of sign-in: their proxy asks Hallkeep about each request.
    FrontCheck {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: FrontCheckCommand,
    },
}

#[derive(Subcommand)]
pub enum FrontCheckCommand {
    /// Put a front check before an app. Prints the key for its proxy, once.
    Add {
        /// The app's short name or its id
        app: String,
        /// Where people open the app, such as wiki.example.com, with its port when that is not the
        /// usual one
        #[arg(long)]
        host: String,
        /// From where the proxy asks, such as 192.0.2.7 or 192.0.2.0/24. Repeat it for more. Without
        /// it that does not matter
        #[arg(long = "network", value_name = "NETWORK")]
        networks: Vec<String>,
        /// Make no key, and know the proxy only by where it asks from. Whatever else can connect from
        /// there can then ask in its place
        #[arg(long, requires = "networks")]
        no_key: bool,
        /// Do not refuse a request that arrives with one of Hallkeep's own headers, which the proxy
        /// ought to have removed
        #[arg(long)]
        allow_sent_headers: bool,
        #[command(flatten)]
        once: Once,
        #[command(flatten)]
        version: Version,
    },
    /// Show the front check of an app, with what its proxy has to be told, but for the key.
    Show {
        /// The app's short name or its id
        app: String,
    },
    /// Change what is given of a front check, and leave the rest as it is.
    Change {
        /// The app's short name or its id
        app: String,
        /// Where people open the app. Everyone signs in anew then
        #[arg(long)]
        host: Option<String>,
        /// From where the proxy asks. These take the place of all that are there
        #[arg(long = "network", value_name = "NETWORK")]
        networks: Vec<String>,
        /// It no longer matters from where the proxy asks. Only when it has a key
        #[arg(long, conflicts_with = "networks")]
        any_network: bool,
        /// Whether a request is refused that arrives with one of Hallkeep's own headers
        #[arg(long, value_name = "true|false")]
        refuse_sent_headers: Option<bool>,
        #[command(flatten)]
        version: Version,
    },
    /// Make a new key for the proxy of an app. The one before stops working at once.
    NewKey {
        /// The app's short name or its id
        app: String,
        #[command(flatten)]
        version: Version,
    },
    /// End the front check of an app. Its proxy is refused from then on.
    End {
        /// The app's short name or its id
        app: String,
        #[command(flatten)]
        version: Version,
    },
}

impl FrontCheck {
    pub(crate) fn place(&self) -> &Place {
        let Self::FrontCheck { place, .. } = self;
        place
    }
}

pub async fn run(server: &Server, command: &FrontCheck) -> Done {
    let FrontCheck::FrontCheck { command, .. } = command;
    match command {
        FrontCheckCommand::Add {
            app,
            host,
            networks,
            no_key,
            allow_sent_headers,
            once,
            version,
        } => {
            let body = json!({
                "host": host,
                "proxy_key": !no_key,
                "proxy_networks": networks,
                "refuse_sent_headers": !allow_sent_headers,
            });
            let ask = Ask::post(&["apps", named(app)?, "front-check"], body);
            let ask = ask
                .once(once.idempotency_key.as_deref())
                .if_version(version.if_version);
            Ok(Said::new(server.ask(ask).await?, |said| {
                let begins = format!(
                    "The app {} has a front check. It is closed once its proxy asks as below, and nobody can reach it around the proxy.",
                    text(said, "/app/title")
                );
                shown(said, &begins)
            }))
        }
        FrontCheckCommand::Show { app } => {
            let ask = Ask::get(&["apps", named(app)?, "front-check"]);
            Ok(Said::new(server.ask(ask).await?, |said| {
                shown(said, &text(said, "/app/title"))
            }))
        }
        FrontCheckCommand::Change {
            app,
            host,
            networks,
            any_network,
            refuse_sent_headers,
            version,
        } => {
            let networks = (*any_network || !networks.is_empty()).then(|| json!(networks));
            let mut body = Map::new();
            for (name, value) in [
                ("host", host.as_ref().map(|host| json!(host))),
                ("proxy_networks", networks),
                ("refuse_sent_headers", refuse_sent_headers.map(Value::Bool)),
            ] {
                body.extend(value.map(|value| (name.to_owned(), value)));
            }
            if body.is_empty() {
                return Err(Problem::usage(
                    "nothing_to_change",
                    "Nothing was said to change.",
                    "Give at least one, such as --host. \"hallkeep front-check change --help\" lists them.",
                ));
            }
            let path = ["apps", named(app)?, "front-check"];
            let ask = Ask::patch(&path, Value::Object(body)).if_version(version.if_version);
            Ok(Said::new(server.ask(ask).await?, |said| {
                shown(said, &text(said, "/app/title"))
            }))
        }
        FrontCheckCommand::NewKey { app, version } => {
            let path = ["apps", named(app)?, "front-check", "proxy-key"];
            let ask = Ask::post(&path, json!({})).if_version(version.if_version);
            Ok(Said::new(server.ask(ask).await?, |said| {
                let begins = format!(
                    "The proxy of the app {} has a new key, and the one before has stopped working. Nobody reaches the app until the proxy has this one.",
                    text(said, "/app/title")
                );
                shown(said, &begins)
            }))
        }
        FrontCheckCommand::End { app, version } => {
            let ask = Ask::delete(&["apps", named(app)?, "front-check"]);
            let ask = ask.if_version(version.if_version);
            Ok(Said::new(server.ask(ask).await?, |said| {
                format!(
                    "The app {} has no front check any more. Its proxy is refused, so nobody reaches {} through it.",
                    text(said, "/app/title"),
                    text(said, "/host")
                )
            }))
        }
    }
}

fn shown(said: &Value, begins: &str) -> String {
    let key = Some(text(said, "/proxy_key")).filter(|key| !key.is_empty());
    let key = key.unwrap_or_else(|| {
        let has = flag(said, "/has_proxy_key");
        if has { "not shown again" } else { "none" }.to_owned()
    });
    let refuses = flag(said, "/refuse_sent_headers");
    let about = pairs(&[
        ("App", text(said, "/app/name")),
        ("Host", text(said, "/host")),
        ("Version", text(said, "/version")),
        ("Proxy's key", key),
        (
            "Proxy asks from",
            joined(said, "/proxy_networks", "anywhere"),
        ),
        (
            "Sent headers",
            if refuses { "refused" } else { "not looked at" }.to_owned(),
        ),
        ("nginx asks at", text(said, "/asks_at/nginx")),
        ("Caddy asks at", text(said, "/asks_at/caddy")),
        ("Traefik asks at", text(said, "/asks_at/traefik")),
        ("Envoy asks at", text(said, "/asks_at/envoy")),
        ("Hallkeep's own path", text(said, "/own_path")),
    ]);
    format!(
        "{begins}\n\n{about}\n\nThe proxy shows its key as Hallkeep-Proxy-Key. docs/front-check has a whole configuration for each.{}",
        notes(said)
    )
}
