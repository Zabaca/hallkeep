//! `hallkeep outside-login`: the logins of other servers, such as Google, by which people may come in (ticket 44).
//! Trying one has no command: a person goes there and back in a browser.

use std::io::Read;

use clap::{Args, Subcommand, ValueEnum};
use serde_json::{Map, Value, json};

use crate::commands::Once;
use crate::place::Place;
use crate::problem::Problem;
use crate::run::{Done, Said, maker, named, notes, person_id};
use crate::server::{Ask, Server};
use crate::shown::{flag, items, pairs, table, text, time};

/// No secret of any server is longer than this. A longer file is not the one that was meant.
const LONGEST_SECRET: u64 = 4096;

#[derive(Subcommand)]
pub enum Outside {
    /// The logins of other servers, such as Google, by which people may come in.
    OutsideLogin {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: OutsideCommand,
    },
}

#[derive(Subcommand)]
pub enum OutsideCommand {
    /// List the organization's outside logins.
    List,
    /// Show one, without its secret, with the return address to enter at the other server.
    Show {
        /// Its id, from "hallkeep outside-login list"
        login: String,
    },
    /// Add one, turned off. The other server wants the return address before it gives out a client ID, so add it
    /// without one, and give both afterwards with "set".
    Add {
        /// Which server says who somebody is
        kind: Kind,
        /// For open-id: what that server calls itself, letter for letter, such as https://login.example.com
        #[arg(long, value_name = "ADDRESS", required_if_eq("kind", "open-id"))]
        issuer: Option<String>,
        #[command(flatten)]
        said: Settings,
        #[command(flatten)]
        once: Once,
    },
    /// Change what is given, and leave the rest as it is. While people sign in by it, only the title changes.
    Set {
        /// Its id, from "hallkeep outside-login list"
        login: String,
        #[command(flatten)]
        said: Settings,
        /// Google only: let every Google account come as far as the door, and not one domain's alone
        #[arg(long, conflicts_with = "only_domain")]
        any_domain: bool,
        /// Ask for no claim any more
        #[arg(long, conflicts_with = "claim")]
        no_claim: bool,
        #[command(flatten)]
        version: AsRead,
    },
    /// Turn one on, so that people sign in by it. Whoever runs the other server can come in from then on as anybody
    /// who is connected to it, so only an owner does it. From a key it waits for an owner's yes.
    TurnOn {
        /// Its id, from "hallkeep outside-login list"
        login: String,
        /// The version that you read with "show": it is turned on only as you read it
        #[arg(long, value_name = "NUMBER")]
        if_version: i64,
    },
    /// Turn one off at once. Whoever is signed in by it alone is asked to sign in again.
    TurnOff {
        /// Its id, from "hallkeep outside-login list"
        login: String,
        /// An agent that it let in, to end in the same step, by its id from "let-in". Repeat it for more
        #[arg(long = "end-agent", value_name = "ID")]
        end_agents: Vec<String>,
    },
    /// Show whom one let in, and the agents that go on without it.
    LetIn {
        /// Its id, from "hallkeep outside-login list"
        login: String,
    },
    /// The accounts at outside logins that a person is known by, also those that they have taken off.
    Accounts {
        /// Their email address or id
        person: String,
    },
    /// Remove an account from a person, because it was never theirs. Whoever had signed in by it as them is signed out
    /// of Hallkeep, and their sign-ins to apps end. An app may keep somebody signed in until they sign out there too. The account is free
    /// for another to connect.
    RemoveAccount {
        /// Their email address or id
        person: String,
        /// The account's id, from "accounts"
        account: String,
    },
    /// Remove one that is off, with its secret.
    Remove {
        /// Its id, from "hallkeep outside-login list"
        login: String,
        #[command(flatten)]
        version: AsRead,
    },
}

#[derive(Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum Kind {
    Google,
    Github,
    /// Any other server that speaks OpenID Connect
    OpenId,
}

/// Which of the people with an account there may come in.
#[derive(Clone, Copy, ValueEnum)]
pub enum LetsIn {
    /// People who are here already, or who were invited
    HereOrInvited,
    /// Whoever comes by it, as a plain member. Not for GitHub, nor for Google without --only-domain
    Everybody,
}

/// What both a new login and a change can say.
#[derive(Args)]
pub struct Settings {
    /// What it is called on the button
    #[arg(long)]
    title: Option<String>,
    /// The client ID that the other server gave out
    #[arg(long = "client-id", value_name = "ID")]
    client_id: Option<String>,
    /// A file with the client secret that the other server gave out, or - for standard input. It is not taken
    /// on the command line, where others on this machine can see it
    #[arg(long = "secret-file", value_name = "FILE")]
    secret_file: Option<String>,
    /// Google only: the domain of your company's accounts there, such as example.com
    #[arg(long = "only-domain", value_name = "DOMAIN")]
    only_domain: Option<String>,
    /// open-id only: a claim that the other server has to have signed, or nobody comes in, such as
    /// department=sales. Only its admin can set it
    #[arg(long, value_name = "CLAIM=TEXT")]
    claim: Option<String>,
    /// Who may come in
    #[arg(long = "lets-in", value_name = "WHO")]
    lets_in: Option<LetsIn>,
}

#[derive(Args)]
pub struct AsRead {
    /// Do it only when the login is still at this version
    #[arg(long, value_name = "NUMBER")]
    if_version: Option<i64>,
}

impl Outside {
    pub(crate) fn place(&self) -> &Place {
        let Self::OutsideLogin { place, .. } = self;
        place
    }
}

impl Settings {
    fn body(&self) -> Result<Map<String, Value>, Problem> {
        let mut body = Map::new();
        let mut says = |name: &str, value: Option<Value>| {
            body.extend(value.map(|value| (name.to_owned(), value)));
        };
        says("title", self.title.as_ref().map(|title| json!(title)));
        says("client_id", self.client_id.as_ref().map(|id| json!(id)));
        let domain = self.only_domain.as_ref();
        says("only_domain", domain.map(|domain| json!(domain)));
        says("lets_in", self.lets_in.map(lets_in));
        if let Some(claim) = &self.claim {
            let Some((claim, is)) = claim.split_once('=') else {
                return Err(Problem::usage(
                    "value_wrong",
                    "--claim has no =.",
                    "Give the claim and what it has to say, such as --claim department=sales.",
                ));
            };
            says("only_with", Some(json!({ "claim": claim, "is": is })));
        }
        if let Some(file) = &self.secret_file {
            says("client_secret", Some(json!(secret_in(file)?)));
        }
        Ok(body)
    }
}

fn lets_in(who: LetsIn) -> Value {
    match who {
        LetsIn::HereOrInvited => json!("here_or_invited"),
        LetsIn::Everybody => json!("everybody"),
    }
}

/// The secret from a file, so that nobody on this machine sees it among the running programs.
fn secret_in(file: &str) -> Result<String, Problem> {
    let wrong = |why: String| {
        Problem::usage(
            "file_unreadable",
            format!("The client secret {why}. Nothing was sent."),
            "Give --secret-file a file with the secret in it, or - and the secret on standard input.",
        )
    };
    let mut read = String::new();
    let done = if file == "-" {
        std::io::stdin()
            .take(LONGEST_SECRET + 1)
            .read_to_string(&mut read)
    } else {
        std::fs::File::open(file)
            .and_then(|opened| opened.take(LONGEST_SECRET + 1).read_to_string(&mut read))
    };
    let long = done.map_err(|error| wrong(format!("could not be read ({})", error.kind())))?;
    if u64::try_from(long).unwrap_or(u64::MAX) > LONGEST_SECRET {
        return Err(wrong("is longer than any server gives out".to_owned()));
    }
    // An editor ends the last line, and that is not of the secret.
    let secret = read.trim_end_matches(['\r', '\n']);
    if secret.is_empty() {
        return Err(wrong("is empty".to_owned()));
    }
    Ok(secret.to_owned())
}

pub(crate) async fn run(server: &Server, command: &Outside) -> Done {
    let Outside::OutsideLogin { command, .. } = command;
    let ask = match command {
        OutsideCommand::List => {
            let ask = Ask::get(&["outside-logins"]);
            return Ok(Said::new(server.ask(ask).await?, listed));
        }
        OutsideCommand::LetIn { login } => {
            let ask = Ask::get(&["outside-logins", named(login)?, "let-in"]);
            return Ok(Said::new(server.ask(ask).await?, let_in));
        }
        OutsideCommand::Accounts { person } => {
            let person = person_id(server, person).await?;
            let ask = Ask::get(&["people", &person, "outside-accounts"]);
            return Ok(Said::new(server.ask(ask).await?, accounts));
        }
        OutsideCommand::RemoveAccount { person, account } => {
            let person = person_id(server, person).await?;
            let path = ["people", &person, "outside-accounts", named(account)?];
            let removed = server.ask(Ask::delete(&path)).await?;
            return Ok(Said::new(removed, |_| {
                "The account is removed from them: whoever had signed in by it as them is signed out of Hallkeep, and their sign-ins to apps end. An app may keep somebody signed in until they sign out there too. The account is free for another to connect, signed in by their own means."
                    .to_owned()
            }));
        }
        OutsideCommand::Show { login } => Ask::get(&["outside-logins", named(login)?]),
        OutsideCommand::Add {
            kind,
            issuer,
            said,
            once,
        } => {
            let mut body = said.body()?;
            let kind = match kind {
                Kind::Google => "google",
                Kind::Github => "github",
                Kind::OpenId => "open_id",
            };
            body.insert("kind".to_owned(), json!(kind));
            body.extend(
                issuer
                    .as_ref()
                    .map(|issuer| ("issuer".to_owned(), json!(issuer))),
            );
            let ask = Ask::post(&["outside-logins"], Value::Object(body));
            ask.once(once.idempotency_key.as_deref())
        }
        OutsideCommand::Set {
            login,
            said,
            any_domain,
            no_claim,
            version,
        } => {
            let login = named(login)?;
            let mut body = said.body()?;
            body.extend(any_domain.then(|| ("only_domain".to_owned(), Value::Null)));
            body.extend(no_claim.then(|| ("only_with".to_owned(), Value::Null)));
            if body.is_empty() {
                return Err(Problem::usage(
                    "nothing_to_change",
                    "Nothing was said to set.",
                    "Give at least one, such as --title. \"hallkeep outside-login set --help\" lists them.",
                ));
            }
            let ask = Ask::patch(&["outside-logins", login], Value::Object(body));
            ask.if_version(version.if_version)
        }
        OutsideCommand::TurnOn { login, if_version } => {
            let path = ["outside-logins", named(login)?, "turn-on"];
            Ask::post(&path, json!({})).if_version(Some(*if_version))
        }
        OutsideCommand::TurnOff { login, end_agents } => {
            let path = ["outside-logins", named(login)?, "turn-off"];
            let body = if end_agents.is_empty() {
                json!({})
            } else {
                json!({ "end_agents": end_agents })
            };
            Ask::post(&path, body)
        }
        OutsideCommand::Remove { login, version } => {
            let ask = Ask::delete(&["outside-logins", named(login)?]);
            let removed = server.ask(ask.if_version(version.if_version)).await?;
            return Ok(Said::new(removed, |login| {
                format!("{} is removed, with its secret.", text(login, "/title"))
            }));
        }
    };
    Ok(Said::new(server.ask(ask).await?, shown))
}

fn kind_of(login: &Value) -> &'static str {
    match text(login, "/kind").as_str() {
        "google" => "Google",
        "github" => "GitHub",
        "open_id" => "OpenID Connect",
        "saml" => "SAML",
        _ => "another",
    }
}

fn state(login: &Value) -> String {
    if flag(login, "/enabled") {
        return "on".to_owned();
    }
    "off".to_owned()
}

fn listed(said: &Value) -> String {
    let logins = items(said, "/logins");
    if logins.is_empty() {
        return "There is no outside login. Add one with \"hallkeep outside-login add google\", \"github\" or \"open-id\"."
            .to_owned();
    }
    let rows = logins
        .iter()
        .map(|one| {
            [
                text(one, "/title"),
                kind_of(one).to_owned(),
                state(one),
                text(one, "/id"),
            ]
        })
        .collect();
    table(["NAME", "KIND", "STATE", "ID"], rows)
}

fn accounts(said: &Value) -> String {
    let accounts = items(said, "/accounts");
    if accounts.is_empty() {
        return "They are known by no account at another server.".to_owned();
    }
    let rows = accounts
        .iter()
        .map(|one| {
            let login = text(one, "/login/title");
            let login = if login.is_empty() {
                let removed = one.pointer("/login_removed").and_then(Value::as_bool);
                let why = if removed == Some(true) {
                    "the login was removed"
                } else {
                    "taken off"
                };
                format!("{why}, {}", text(one, "/issuer"))
            } else {
                login
            };
            [
                login,
                text(one, "/address"),
                time(one, "/connected_at"),
                text(one, "/id"),
            ]
        })
        .collect();
    table(["LOGIN", "ADDRESS THERE", "SINCE", "ID"], rows)
}

/// Who did something to a login, where the answer says it.
fn by_whom(login: &Value, at: &str) -> Option<String> {
    let by = login.pointer(at)?;
    Some(match text(by, "/kind").as_str() {
        "operator" => "somebody at the machine".to_owned(),
        "agent" => format!("the agent {}", text(by, "/name")),
        _ => text(by, "/name"),
    })
}

fn shown(login: &Value) -> String {
    let or = |at: &str, none: &str| {
        let said = text(login, at);
        if said.is_empty() {
            none.to_owned()
        } else {
            said
        }
    };
    let tried = if text(login, "/tried_at").is_empty() {
        "not since it was last changed".to_owned()
    } else {
        let by = by_whom(login, "/tried_by");
        let by = by.map_or_else(String::new, |by| format!(" by {by}"));
        format!("{}{by}", time(login, "/tried_at"))
    };
    let who = match text(login, "/lets_in").as_str() {
        "everybody" => "whoever comes by it",
        _ => "people who are here or invited",
    };
    let secret = if flag(login, "/has_secret") {
        "here, and not shown"
    } else {
        "not given"
    };
    let mut about = vec![("Kind", kind_of(login).to_owned()), ("State", state(login))];
    // Whoever turns it on takes the word of this server, and of whoever set it up.
    let server = text(login, "/issuer");
    let server = if server.is_empty() {
        kind_of(login).to_owned()
    } else {
        server
    };
    about.push(("Server", server));
    about.extend(by_whom(login, "/set_up_by").map(|by| ("Set up by", by)));
    if !text(login, "/only_domain").is_empty() {
        about.push(("Only of", text(login, "/only_domain")));
    }
    if !text(login, "/only_with/claim").is_empty() {
        let claim = text(login, "/only_with/claim");
        about.push((
            "Only with",
            format!("{claim} = {}", text(login, "/only_with/is")),
        ));
    }
    about.extend([
        ("Lets in", who.to_owned()),
        ("Who could come", text(login, "/who_could_come")),
        ("Return address", text(login, "/return_address")),
        ("Client ID", or("/client_id", "not given")),
        ("Secret", secret.to_owned()),
        ("Tried", tried),
        ("Try it at", text(login, "/try_address")),
        ("Version", text(login, "/version")),
        ("Id", text(login, "/id")),
    ]);
    let title = text(login, "/title");
    format!("{title}\n{}{}", pairs(&about), notes(login))
}

fn let_in(said: &Value) -> String {
    let count = |at: &str| text(said, &format!("/people/{at}"));
    let mut about = vec![("Connected", count("connected"))];
    if count("connected") != "0" {
        about.extend([
            ("Joined or came back in 7 days", count("joined_lately")),
            ("Of the others, address not said", count("address_not_said")),
            ("Have to set something up first", count("sets_up")),
            ("Have nothing else", count("no_way")),
        ]);
    }
    let mut told = pairs(&about);
    let connected = items(said, "/connected");
    if !connected.is_empty() {
        let rows = connected
            .iter()
            .map(|one| [text(one, "/name"), time(one, "/connected_at")])
            .collect();
        told.push_str(&format!("\n\n{}", table(["CONNECTED", "SINCE"], rows)));
    }
    let agents = items(said, "/agents");
    if agents.is_empty() {
        told.push_str("\n\nNo agent goes on that it let in.");
    } else {
        let rows = agents
            .iter()
            .map(|one| [text(one, "/name"), maker(&one["key"]), text(one, "/id")])
            .collect();
        let all = text(said, "/agents_in_all");
        told.push_str(&format!(
            "\n\nAgents that it let in, {all} in all. End one as it is turned off with \"--end-agent ID\".\n\n{}",
            table(["AGENT", "KEY MADE BY", "ID"], rows)
        ));
    }
    told.push_str(
        "\n\nWhoever came in by it may also have invited somebody or made them an admin: \"hallkeep audit\" has that.",
    );
    told
}
