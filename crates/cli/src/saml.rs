//! What apps with SAML know the organization's login by, and its keys (ticket 32e-2). `Command` in `commands`
//! flattens it. Apps themselves are under `app`.

use clap::Subcommand;
use serde_json::{Value, json};

use crate::place::Place;
use crate::run::{Done, Said, named, notes};
use crate::server::{Ask, Server};
use crate::shown::{clean, items, pairs, text};

#[derive(Subcommand)]
pub enum Saml {
    /// What apps that use SAML are told of the organization's login, and the keys it signs with.
    Saml {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: SamlCommand,
    },
}

#[derive(Subcommand)]
pub enum SamlCommand {
    /// Show its id, its addresses and its certificates, as an app's own settings page asks for them.
    Show,
    /// Make the first key, which signs at once, or the next one beside it. That one signs nothing until
    /// "hallkeep saml sign-with" says so.
    NewKey,
    /// Go over to another key. Each app has to have its certificate before that, or it lets nobody in.
    SignWith {
        /// The key's id, from "hallkeep saml show"
        #[arg(value_name = "KEY")]
        saml_key: String,
    },
    /// End the key that does not sign, for good.
    EndKey {
        /// The key's id, from "hallkeep saml show"
        #[arg(value_name = "KEY")]
        saml_key: String,
    },
}

impl Saml {
    pub(crate) fn place(&self) -> &Place {
        let Self::Saml { place, .. } = self;
        place
    }
}

pub async fn run(server: &Server, command: &Saml) -> Done {
    let Saml::Saml { command, .. } = command;
    let (ask, begins) = match command {
        SamlCommand::Show => (
            Ask::get(&["saml"]),
            "What an app's own settings page asks for:",
        ),
        SamlCommand::NewKey => (
            Ask::post(&["saml", "keys"], json!({})),
            "There is a new key. If there was one before, that one goes on signing: give the new certificate to each app, and then go over with \"hallkeep saml sign-with\".",
        ),
        SamlCommand::SignWith { saml_key } => (
            Ask::post(&["saml", "keys", named(saml_key)?, "sign"], json!({})),
            "Every answer is signed with this key now. An app that does not have its certificate lets nobody in. The way back is the same command with the other key.",
        ),
        SamlCommand::EndKey { saml_key } => (
            Ask::delete(&["saml", "keys", named(saml_key)?]),
            "The key has ended, and apps are not told of its certificate any more. If somebody else may have it, take that certificate out of every app.",
        ),
    };
    Ok(Said::new(server.ask(ask).await?, |login| {
        shown(login, begins)
    }))
}

fn shown(login: &Value, begins: &str) -> String {
    let mut said = format!("{begins}\n\n{}", addresses(login, ""));
    for key in items(login, "/keys") {
        let state = match text(key, "/state").as_str() {
            "active" => "signs".to_owned(),
            "next" => "the next one, signs nothing yet".to_owned(),
            "former" => "signed before".to_owned(),
            other => other.to_owned(),
        };
        said.push_str(&format!("\n\nKey {} ({state})", text(key, "/id")));
        if let Some(one) = key.get("certificate").filter(|one| !one.is_null()) {
            said.push_str(&format!("\n{}", certificate(one)));
        }
    }
    said + &notes(login)
}

/// By the names that most settings pages have for them.
fn addresses(login: &Value, at: &str) -> String {
    let at = |name: &str| text(login, &format!("{at}/{name}"));
    pairs(&[
        ("Issuer, or entity id", at("id")),
        ("Sign-in address (SSO URL)", at("sign_in_address")),
        ("Metadata", at("metadata_address")),
    ])
}

fn certificate(one: &Value) -> String {
    let about = pairs(&[
        ("Ends at", text(one, "/ends_at")),
        ("Fingerprint", text(one, "/fingerprint")),
    ]);
    let pem = one.get("pem").and_then(Value::as_str).unwrap_or_default();
    let pem: Vec<_> = pem.lines().map(clean).collect();
    format!("{about}\n{}", pem.join("\n"))
}

/// What the settings page of one app asks for. Nothing for an app that uses something else.
pub(crate) fn of_app(app: &Value) -> String {
    const AT: &str = "/saml_settings";
    if app.pointer(AT).is_none_or(Value::is_null) {
        return String::new();
    }
    let mut said = format!(
        "\n\nIts own settings page asks for some of these:\n\n{}",
        addresses(app, AT)
    );
    for one in items(app, "/saml_settings/certificates") {
        said.push_str(&format!("\n\nCertificate\n{}", certificate(one)));
    }
    said
}
