//! `hallkeep outside-login`: the logins of other servers, such as Google, by which people may come in (ticket 44), and
//! a company's own server by SAML (ticket 45). Trying one has no command: a person goes there and back in a browser.

use std::io::Read;

use clap::{Args, Subcommand, ValueEnum};
use serde_json::{Map, Value, json};

use crate::commands::Once;
use crate::place::Place;
use crate::problem::Problem;
use crate::run::{Done, Said, maker, named, notes, person_id};
use crate::saml::in_file;
use crate::server::{Ask, Server};
use crate::shown::{clean, flag, items, joined, pairs, quoted, table, text, time};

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
    /// without one, and give both afterwards with "set". It is the same with SAML: add it with --title, put "Our ID"
    /// into that server, and give what it calls itself, its sign-in address and its certificate afterwards. Whoever
    /// connects by a second login at the same server is not known by the first any more. With saml a server has one.
    Add {
        /// Which server says who somebody is
        kind: Kind,
        /// For open-id and saml: what that server calls itself, letter for letter, such as
        /// https://login.example.com. With saml it can be given later, and once
        #[arg(long, value_name = "ADDRESS", required_if_eq("kind", "open-id"))]
        issuer: Option<String>,
        #[command(flatten)]
        said: Box<Settings>,
        /// saml only: a file with a certificate that the server signs with, or - for standard input. Repeat it
        /// for more. Take it from the server's own settings, not from a message
        #[arg(long = "certificate", value_name = "FILE")]
        certificates: Vec<String>,
        #[command(flatten)]
        once: Once,
    },
    /// Change what is given, and leave the rest as it is. While people sign in by it, only the title changes, and
    /// with saml also the attributes, the sign-in address and the certificates. Another sign-in address signs
    /// everybody out who came in by the login. Apps are told nothing: somebody who is in one stays there until it asks
    /// again. Nobody has tried the new address: try it on its page right after.
    Set {
        /// Its id, from "hallkeep outside-login list"
        login: String,
        #[command(flatten)]
        said: Box<Settings>,
        /// Google only: let every Google account come as far as the door, and not one domain's alone
        #[arg(long, conflicts_with = "only_domain")]
        any_domain: bool,
        /// Ask for no claim any more
        #[arg(long, conflicts_with = "claim")]
        no_claim: bool,
        /// saml only, and once: what the server calls itself, letter for letter
        #[arg(long, value_name = "ADDRESS", conflicts_with_all = ["metadata_file", "metadata_address"])]
        issuer: Option<String>,
        /// saml only: take the sign-in address, the certificates and, the first time, what the server calls itself
        /// from this file of its metadata, or - for standard input. "read" shows what is in it first. A certificate that
        /// the login has and the metadata has not goes, and --because has to say why
        #[arg(long, value_name = "FILE", conflicts_with_all = ["metadata_address", "sign_in_address"])]
        metadata_file: Option<String>,
        /// saml only: the same from where the server has its metadata. Hallkeep reads it there
        #[arg(long, value_name = "ADDRESS", conflicts_with = "sign_in_address")]
        metadata_address: Option<String>,
        /// saml only, with metadata: why the certificates go that it does not have, as with "remove-certificate"
        #[arg(long, value_name = "WHY")]
        because: Option<Because>,
        /// saml only: no attribute holds the email address any more
        #[arg(long, conflicts_with = "address_attribute")]
        no_address_attribute: bool,
        /// saml only: no attribute holds the name any more
        #[arg(long, conflicts_with = "name_attribute")]
        no_name_attribute: bool,
        #[command(flatten)]
        version: AsRead,
    },
    /// saml only: say what a server's metadata has in it. It changes nothing.
    Read {
        /// A file with the metadata, or - for standard input
        #[arg(long, required_unless_present = "address", conflicts_with = "address")]
        file: Option<String>,
        /// Where the server has it. Hallkeep reads it there
        #[arg(long)]
        address: Option<String>,
    },
    /// saml only: add a certificate that the server signs with, beside those that are there. Whoever has its key can
    /// come in as anybody who uses the login.
    AddCertificate {
        /// Its id, from "hallkeep outside-login list"
        login: String,
        /// A file with the certificate, or - for standard input
        #[arg(value_name = "FILE")]
        file: String,
    },
    /// saml only: take a certificate away, and say why. Where people come in by the login or are connected to it, only
    /// an owner can put one back, also where none is left.
    RemoveCertificate {
        /// Its id, from "hallkeep outside-login list"
        login: String,
        /// The certificate's fingerprint, from "show"
        fingerprint: String,
        /// replaced signs nobody out. key-may-be-known takes each certificate of this login with that key, and
        /// no login here takes one with it anew: another one that has it already keeps it, and is named. Everybody who came by the login signs in again. Apps are told nothing: somebody who is in one stays there until it asks again.
        /// "hallkeep outside-login let-in" says whom it let in: end their sessions in the apps themselves
        #[arg(long, value_name = "WHY")]
        because: Because,
    },
    /// Turn one on, so that people sign in by it. Whoever runs the other server can come in from then on as anybody
    /// who is connected to it, so only an owner does it. From a key it waits for an owner's yes. With SAML, "show" says
    /// who set each certificate and the address where people sign in: read that first. Reading SAML is new here, and
    /// nobody from outside has audited it.
    TurnOn {
        /// Its id, from "hallkeep outside-login list"
        login: String,
        /// The version that you read with "show": it is turned on only as you read it
        #[arg(long, value_name = "NUMBER")]
        if_version: i64,
        /// With SAML: a certificate that stays though it did not sign the last try, by its fingerprint. Repeat it for
        /// more
        #[arg(long = "keep-certificate", value_name = "FINGERPRINT")]
        kept: Vec<String>,
        /// With SAML, where that server tells people apart by their email address: you make sure that an address never
        /// goes to somebody else, or you take whoever had it out here first
        #[arg(long)]
        names_are_addresses: bool,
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
    /// Remove one that is off, with its secret. An account is known by the login that it was connected by last, so
    /// whoever had connected theirs by another login at the same server before connects it there again.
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
    /// A company's own server that speaks SAML
    Saml,
}

/// Why a certificate is taken away.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Because {
    /// The server signs with another one now
    Replaced,
    /// Somebody else may have its key
    KeyMayBeKnown,
}

impl Because {
    fn sent(self) -> &'static str {
        match self {
            Self::Replaced => "replaced",
            Self::KeyMayBeKnown => "key_may_be_known",
        }
    }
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
    /// saml only: where people sign in at the server. It begins with https://
    #[arg(long = "sign-in-address", value_name = "ADDRESS")]
    sign_in_address: Option<String>,
    /// saml only: the attribute that holds the email address of whoever comes, by the name that the server gives it
    #[arg(long = "address-attribute", value_name = "NAME")]
    address_attribute: Option<String>,
    /// saml only: the attribute that holds their name
    #[arg(long = "name-attribute", value_name = "NAME")]
    name_attribute: Option<String>,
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
    /// What of this is said of a server that speaks SAML.
    fn saml(&self) -> Map<String, Value> {
        [
            ("sign_in_address", &self.sign_in_address),
            ("address_attribute", &self.address_attribute),
            ("name_attribute", &self.name_attribute),
        ]
        .into_iter()
        .filter_map(|(name, value)| Some((name.to_owned(), json!(value.as_ref()?))))
        .collect()
    }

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
        OutsideCommand::Read { file, address } => {
            let said = read_metadata(server, file.as_deref(), "--file", address.as_deref()).await?;
            return Ok(Said::new(said, metadata));
        }
        OutsideCommand::AddCertificate { login, file } => {
            let new = in_file(file, "FILE")?;
            return certificates(server, named(login)?, |mut kept| {
                kept.push(new);
                Ok((kept, None))
            })
            .await;
        }
        OutsideCommand::RemoveCertificate {
            login,
            fingerprint,
            because,
        } => {
            let because = because.sent();
            return certificates(server, named(login)?, |mut kept| {
                let was = kept.len();
                kept.retain(|one| !one.eq_ignore_ascii_case(fingerprint));
                if kept.len() == was {
                    return Err(Problem::usage(
                        "value_wrong",
                        "It has no certificate with that fingerprint. Nothing was sent.",
                        "\"hallkeep outside-login show\" lists those that it has.",
                    ));
                }
                Ok((kept, Some(because)))
            })
            .await;
        }
        OutsideCommand::Show { login } => Ask::get(&["outside-logins", named(login)?]),
        OutsideCommand::Add {
            kind,
            issuer,
            said,
            certificates,
            once,
        } => {
            let mut body = said.body()?;
            let mut saml = said.saml();
            if !certificates.is_empty() {
                let each = certificates
                    .iter()
                    .map(|file| in_file(file, "--certificate"));
                let each: Vec<_> = each.collect::<Result<_, _>>()?;
                saml.insert("certificates".to_owned(), json!(each));
            }
            if !saml.is_empty() {
                body.insert("saml".to_owned(), Value::Object(saml));
            }
            let kind = match kind {
                Kind::Google => "google",
                Kind::Github => "github",
                Kind::OpenId => "open_id",
                Kind::Saml => "saml",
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
            issuer,
            metadata_file,
            metadata_address,
            because,
            no_address_attribute,
            no_name_attribute,
            version,
        } => {
            let login = named(login)?;
            let mut body = said.body()?;
            body.extend(any_domain.then(|| ("only_domain".to_owned(), Value::Null)));
            body.extend(no_claim.then(|| ("only_with".to_owned(), Value::Null)));
            body.extend(
                issuer
                    .as_ref()
                    .map(|issuer| ("issuer".to_owned(), json!(issuer))),
            );
            let mut saml = said.saml();
            saml.extend(
                no_address_attribute.then(|| ("address_attribute".to_owned(), Value::Null)),
            );
            saml.extend(no_name_attribute.then(|| ("name_attribute".to_owned(), Value::Null)));
            let (mut read, mut gone) = (version.if_version, Vec::new());
            let (mut left_out, mut kept) = (Vec::new(), Vec::new());
            if metadata_file.is_some() || metadata_address.is_some() {
                let file = metadata_file.as_deref();
                let at = metadata_address.as_deref();
                let said = read_metadata(server, file, "--metadata-file", at).await?;
                let now = server.ask(Ask::get(&["outside-logins", login])).await?;
                // What was read is held to the login as it stood when it was held against it.
                read = read.or_else(|| now.get("version").and_then(Value::as_i64));
                let is = raw(&now, "/issuer");
                let theirs = raw(&said, "/issuer");
                if is.is_empty() {
                    body.insert("issuer".to_owned(), json!(theirs));
                } else if is != theirs {
                    return Err(Problem::usage(
                        "value_wrong",
                        format!(
                            "That metadata is of another server: it calls itself {}. Nothing was sent.",
                            clean(theirs)
                        ),
                        "Add another login for it.",
                    ));
                }
                saml.insert(
                    "sign_in_address".to_owned(),
                    json!(raw(&said, "/sign_in_address")),
                );
                // One that is not taken again does not keep the others out. One that is here still stays.
                let has = |one: &&Value| {
                    let all = items(&now, "/saml/certificates").iter();
                    all.map(|there| raw(there, "/fingerprint"))
                        .any(|there| there == raw(one, "/fingerprint"))
                };
                let (out, each): (Vec<_>, Vec<_>) = items(&said, "/certificates")
                    .iter()
                    .partition(|one| flag(one, "/key_may_be_known") && !has(one));
                left_out.extend(out.iter().map(|one| raw(one, "/fingerprint").to_owned()));
                if each.is_empty() {
                    return Err(Problem::usage(
                        "value_wrong",
                        "Somebody said here that others may have the key of each certificate in that metadata, so none of them is taken anew. Nothing was sent.",
                        "Have that server make a new key, and read its metadata again.",
                    ));
                }
                let known = each.iter().filter(|one| flag(one, "/key_may_be_known"));
                kept.extend(known.map(|one| raw(one, "/fingerprint").to_owned()));
                let each: Vec<_> = each.iter().map(|one| raw(one, "/pem")).collect();
                saml.insert("certificates".to_owned(), json!(each));
                gone = not_in(&now, &said);
                if !gone.is_empty() && because.is_none() {
                    return Err(Problem::usage(
                        "value_missing",
                        format!(
                            "That metadata does not have each certificate that the login has, so this would take away {}. Nothing was sent.",
                            gone.join(" and ")
                        ),
                        "If the server uses others now, say so with --because replaced. If it is about to, add the new one beside those that are there, with \"hallkeep outside-login add-certificate\".",
                    ));
                }
            }
            if let Some(because) = because {
                if gone.is_empty() {
                    return Err(Problem::usage(
                        "value_wrong",
                        "No certificate goes, so there is no reason to say. Nothing was sent.",
                        "Leave --because out. \"hallkeep outside-login remove-certificate\" takes one away by its fingerprint.",
                    ));
                }
                saml.insert("taken_because".to_owned(), json!(because.sent()));
            }
            if !saml.is_empty() {
                body.insert("saml".to_owned(), Value::Object(saml));
            }
            if body.is_empty() {
                return Err(Problem::usage(
                    "nothing_to_change",
                    "Nothing was said to set.",
                    "Give at least one, such as --title. \"hallkeep outside-login set --help\" lists them.",
                ));
            }
            let ask = Ask::patch(&["outside-logins", login], Value::Object(body));
            let set = server.ask(ask.if_version(read)).await?;
            return Ok(Said::new(set, |login| {
                let went = gone.iter().map(|one| format!("\n\nTaken away: {one}"));
                let out = left_out.iter().map(|one| {
                    format!("\n\nLeft out: {one}. Somebody said here that others may have its key. Take it out at that server too, and see that it signs with another one.")
                });
                let stays = kept.iter().map(|one| {
                    format!("\n\nStill there: {one}. Somebody said here that others may have its key, and this login goes on believing it. Take it away with \"hallkeep outside-login remove-certificate {} {one} --because key-may-be-known\".", text(login, "/id"))
                });
                shown(login) + &went.chain(out).chain(stays).collect::<String>()
            }));
        }
        OutsideCommand::TurnOn {
            login,
            if_version,
            kept,
            names_are_addresses,
        } => {
            let path = ["outside-logins", named(login)?, "turn-on"];
            let mut body = Map::new();
            if !kept.is_empty() {
                body.insert("kept_certificates".to_owned(), json!(kept));
            }
            if *names_are_addresses {
                body.insert("names_are_addresses".to_owned(), json!(true));
            }
            Ask::post(&path, Value::Object(body)).if_version(Some(*if_version))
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
                let with = match text(login, "/kind").as_str() {
                    "saml" => "certificates",
                    _ => "secret",
                };
                format!(
                    "{} is removed, with its {with}. Whoever had connected their account by another login at the same server before connects it there again.",
                    text(login, "/title")
                )
            }));
        }
    };
    Ok(Said::new(server.ask(ask).await?, shown))
}

/// A text of an answer as it came, to be sent on. [`text`] is for what is shown.
fn raw<'a>(value: &'a Value, at: &str) -> &'a str {
    value
        .pointer(at)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// What the server says of itself, as Hallkeep reads it. Nothing is saved.
async fn read_metadata(
    server: &Server,
    file: Option<&str>,
    flag: &str,
    address: Option<&str>,
) -> Result<Value, Problem> {
    let from = match file {
        Some(file) => json!({ "text": in_file(file, flag)? }),
        None => json!({ "address": address }),
    };
    let ask = Ask::post(&["outside-logins", "metadata"], from);
    server.ask(ask).await.map_err(Problem::by_flags)
}

/// Changes which certificates a login has. The list is all that there are to be, so it is made from the one that is
/// read, and held to that version: a list from before would take out what somebody added meanwhile.
async fn certificates(
    server: &Server,
    login: &str,
    becomes: impl FnOnce(Vec<String>) -> Result<(Vec<String>, Option<&'static str>), Problem>,
) -> Done {
    let now = server.ask(Ask::get(&["outside-logins", login])).await?;
    if text(&now, "/kind") != "saml" {
        return Err(Problem::usage(
            "value_wrong",
            "Only a login by SAML has certificates here. Nothing was sent.",
            "\"hallkeep outside-login list\" says of which kind each is.",
        ));
    }
    let kept = items(&now, "/saml/certificates")
        .iter()
        .map(|one| raw(one, "/fingerprint").to_owned())
        .collect();
    let (all, because) = becomes(kept)?;
    let mut saml = Map::new();
    saml.insert("certificates".to_owned(), json!(all));
    saml.extend(because.map(|because| ("taken_because".to_owned(), json!(because))));
    let ask = Ask::patch(&["outside-logins", login], json!({ "saml": saml }));
    let ask = ask.if_version(now.get("version").and_then(Value::as_i64));
    Ok(Said::new(server.ask(ask).await?, shown))
}

/// Which certificates of the login the metadata does not have, by their fingerprints.
fn not_in(login: &Value, metadata: &Value) -> Vec<String> {
    let theirs = items(metadata, "/certificates").iter();
    let theirs: Vec<_> = theirs.map(|one| raw(one, "/fingerprint")).collect();
    let all = items(login, "/saml/certificates").iter();
    all.map(|one| raw(one, "/fingerprint"))
        .filter(|one| !theirs.contains(one))
        .map(str::to_owned)
        .collect()
}

/// What the metadata says. Whoever wrote it says where people type their password, so it is for a person to look at.
fn metadata(said: &Value) -> String {
    let about = pairs(&[
        ("It calls itself", text(said, "/issuer")),
        ("People sign in at", text(said, "/sign_in_address")),
    ]);
    let mut shown = format!("What the metadata says of the server:\n\n{about}");
    for one in items(said, "/certificates") {
        let about = pairs(&[
            ("Ends at", text(one, "/ends_at")),
            ("Fingerprint", text(one, "/fingerprint")),
        ]);
        shown.push_str(&format!("\n\nIt signs with\n{about}"));
        if flag(one, "/key_may_be_known") {
            shown.push_str("\nSomebody said here that others may have its key, so no login takes it anew. Have that server use another one.");
        }
    }
    let host = text(said, "/sign_in_host");
    shown.push_str(&format!(
        "\n\nNothing shows that this is your server's own, and whoever wrote it could come in as anybody who uses the login. Is {host} your company's? Then give the same to \"hallkeep outside-login set\" with --metadata-file or --metadata-address."
    ));
    shown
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
        return "There is no outside login. Add one with \"hallkeep outside-login add google\", \"github\", \"open-id\" or \"saml\"."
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
        _ => quoted(by, "/name"),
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
    ]);
    if text(login, "/kind") == "saml" {
        about.extend([
            ("Our ID, and our metadata", text(login, "/saml/our_id")),
            ("Where answers go", text(login, "/return_address")),
            (
                "People sign in at",
                or("/saml/sign_in_address", "not given"),
            ),
            (
                "Attribute for the address",
                or("/saml/address_attribute", "none"),
            ),
            ("Attribute for the name", or("/saml/name_attribute", "none")),
        ]);
    } else {
        about.extend([
            ("Return address", text(login, "/return_address")),
            ("Client ID", or("/client_id", "not given")),
            ("Secret", secret.to_owned()),
        ]);
    }
    about.extend([
        ("Tried", tried),
        ("Try it at", text(login, "/try_address")),
        ("Version", text(login, "/version")),
        ("Id", text(login, "/id")),
    ]);
    let title = text(login, "/title");
    let mut all = pairs(&about);
    if text(login, "/kind") == "saml" {
        all.push_str(&believed(login));
    }
    format!("{title}\n{all}{}", notes(login))
}

/// Whoever set something, or on whose word an agent did, where they left since.
fn who_left<'a>(saml: &'a Value, at: &Value, by: &str, word: &str) -> Option<&'a Value> {
    let who = if text(at, &format!("{by}/kind")) == "person" {
        by
    } else {
        word
    };
    let id = text(at, &format!("{who}/id"));
    let mut people = items(saml, "/people").iter();
    people.find(|one| text(one, "/id") == id && !text(one, "/left_at").is_empty())
}

/// Who set something, on whose word and when.
fn put(saml: &Value, at: &Value, by: &str, word: &str, when: &str, is_new: bool) -> String {
    let left = who_left(saml, at, by, word).map(|one| {
        let day: String = text(one, "/left_at").chars().take(10).collect();
        let name = quoted(one, "/name");
        if text(one, "/address").is_empty() {
            format!("somebody who left on {day} and whose name was taken out since")
        } else {
            format!("{name}, who left on {day}")
        }
    });
    let is_agents = text(at, &format!("{by}/kind")) == "agent";
    let Some(by) = left
        .clone()
        .filter(|_| !is_agents)
        .or_else(|| by_whom(at, by))
    else {
        return "not known".to_owned();
    };
    let word = left.unwrap_or_else(|| quoted(at, &format!("{word}/name")));
    let word = if word.is_empty() || !is_agents {
        String::new()
    } else {
        format!(", on the word of {word}")
    };
    let new = if is_new {
        ", after the login was last turned on"
    } else {
        ""
    };
    format!("by {by}{word}, {}{new}", time(at, when))
}

/// What a login by SAML believes, with who put it there. Whoever turns it on answers for that.
fn believed(login: &Value) -> String {
    let saml = login.get("saml").unwrap_or(&Value::Null);
    // Where it never was on, all of it is new, and to say so of each says nothing.
    let was_on = !text(saml, "/turned_on_at").is_empty();
    let mut told = String::new();
    let mut add = |title: &str, about: &[(&str, String)]| {
        told.push_str(&format!("\n\n{title}\n{}", pairs(about)));
    };
    for one in items(saml, "/certificates") {
        let signed = text(one, "/last_signed_at");
        let tried = match text(one, "/in_last_try").as_str() {
            "signed" => "signed it",
            "same_key" => "did not sign it, and has the key of the one that did",
            "nothing" => "did not sign it: nothing shows that it is that server's",
            _ => "not tried since it was last changed",
        };
        let mut about = vec![
            ("Ends", time(one, "/ends_at")),
            (
                "Added",
                put(
                    saml,
                    one,
                    "/added_by",
                    "/added_on_word_of",
                    "/added_at",
                    was_on && flag(one, "/is_new"),
                ),
            ),
            ("Last try", tried.to_owned()),
            (
                "Last signed",
                if signed.is_empty() {
                    "never".to_owned()
                } else if flag(one, "/signs_people_in") {
                    time(one, "/last_signed_at")
                } else {
                    format!(
                        "{}, in a try by somebody who is no owner, which shows nothing",
                        time(one, "/last_signed_at")
                    )
                },
            ),
        ];
        if who_left(saml, one, "/added_by", "/added_on_word_of").is_some() {
            about.push((
                "Key",
                "whoever left may still have it, and whoever has it can come in as anybody who is connected"
                    .to_owned(),
            ));
        }
        if flag(one, "/is_authority") {
            about.push((
                "Authority",
                "it says that it may sign other certificates".to_owned(),
            ));
        }
        add(
            &format!("Certificate {}", text(one, "/fingerprint")),
            &about,
        );
    }
    if !text(saml, "/sign_in_address").is_empty() {
        let (by, word) = ("/sign_in_set_by", "/sign_in_set_on_word_of");
        let is_new = was_on && flag(saml, "/sign_in_is_new");
        let set = put(saml, saml, by, word, "/sign_in_set_at", is_new);
        let mut about = vec![("Set", set)];
        if who_left(saml, saml, by, word).is_some() {
            let look = "whoever left chose it, so see that it is still that server's";
            about.push(("Look at it", look.to_owned()));
        }
        let at = format!("Sign-in address {}", text(saml, "/sign_in_address"));
        add(&at, &about);
    }
    if flag(saml, "/last_try/name_is_address") {
        told.push_str("\n\nThat server tells people apart by their email address. When an address goes to somebody else there, they come in as the person before them.");
    }
    let people = items(saml, "/people");
    if !people.is_empty() {
        let rows = people.iter().map(|one| {
            let before = [
                joined(one, "/names_before", ""),
                joined(one, "/addresses_before", ""),
            ];
            let before = before.into_iter().filter(|one| !one.is_empty());
            [
                text(one, "/name"),
                text(one, "/address"),
                before.collect::<Vec<_>>().join(", "),
                time(one, "/left_at"),
            ]
        });
        let titles = ["WHO SET IT", "ADDRESS", "CALLED BEFORE", "LEFT"];
        let who = table(titles, rows.collect());
        told.push_str(&format!("\n\n{who}"));
    }
    told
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Refusal R69: whoever turns one on reads who set what, with whose word it was and what they were called.
    #[test]
    fn what_a_login_by_saml_believes_is_shown_with_who_set_it() {
        let mut login = json!({ "saml": {
            "sign_in_address": "https://sso.example.com/in",
            "sign_in_set_at": "2026-12-29T10:05:00Z",
            "sign_in_set_by": { "kind": "person", "name": "Robin Vega" },
            "sign_in_is_new": false,
            "turned_on_at": "2026-12-29T11:05:00Z",
            "last_try": { "name_is_address": true },
            "certificates": [{
                "fingerprint": "AB:CD",
                "ends_at": "2032-01-09T12:00:00Z",
                "added_at": "2026-12-29T12:05:00Z",
                "added_by": { "kind": "agent", "name": "watcher" },
                "added_on_word_of": { "name": "Vera" },
                "is_new": true,
                "is_authority": true,
                "in_last_try": "nothing",
            }],
            "people": [{
                "name": "Vera",
                "address": "vera@example.com",
                "names_before": ["Vera of the server"],
                "addresses_before": [],
            }],
        }});
        let told = believed(&login);
        for one in [
            "Certificate AB:CD\n",
            "by the agent watcher, on the word of \"Vera\", 2026-12-29 12:05 UTC, after the login was last turned on\n",
            "did not sign it: nothing shows that it is that server's\n",
            "it says that it may sign other certificates",
            "Sign-in address https://sso.example.com/in\n  Set  by \"Robin Vega\", 2026-12-29 10:05 UTC\n",
            "by their email address",
            "Vera        vera@example.com  Vera of the server",
        ] {
            assert!(told.contains(one), "{one}: {told}");
        }
        login["saml"]["turned_on_at"] = Value::Null;
        assert!(!believed(&login).contains("last turned on"));
    }

    #[test]
    fn whoever_set_something_and_left_is_said_to_have_left() {
        let certificate = |of: &str, by: Value, word: Value| {
            json!({
                "fingerprint": of,
                "added_at": "2026-12-29T12:05:00Z",
                "added_by": by,
                "added_on_word_of": word,
            })
        };
        let mal = json!({ "kind": "person", "id": "1", "name": "Mal" });
        let watcher = json!({ "kind": "agent", "id": "9", "name": "watcher" });
        let robin = json!({ "kind": "person", "id": "3", "name": "Robin" });
        let login = json!({ "saml": {
            "sign_in_address": "https://sso.example.com/in",
            "sign_in_set_at": "2026-12-29T10:05:00Z",
            "sign_in_set_by": mal,
            "certificates": [
                certificate("AA", watcher.clone(), json!({ "id": "2", "name": "somebody who left" })),
                certificate("BB", watcher, json!({ "id": "3", "name": "Robin" })),
                certificate("CC", robin, Value::Null),
            ],
            "people": [
                { "id": "1", "name": "Mal", "address": "mal@example.com", "left_at": "2026-12-30T09:00:00Z" },
                { "id": "2", "name": "somebody who left", "address": null, "left_at": "2025-11-25T09:00:00Z" },
                { "id": "3", "name": "Robin", "address": "robin@example.com", "left_at": null },
            ],
        }});
        let told = believed(&login);
        for one in [
            "by the agent watcher, on the word of somebody who left on 2025-11-25 and whose name was taken out since, 2026-12-29 12:05 UTC\n",
            "by the agent watcher, on the word of \"Robin\", 2026-12-29 12:05 UTC\n",
            "by \"Robin\", 2026-12-29 12:05 UTC\n",
            "by \"Mal\", who left on 2026-12-30, 2026-12-29 10:05 UTC\n",
            "whoever left chose it, so see that it is still that server's",
        ] {
            assert!(told.contains(one), "{one}: {told}");
        }
        assert_eq!(told.matches("can come in as anybody").count(), 1, "{told}");
        assert!(told.contains("mal@example.com") && told.contains("2026-12-30 09:00 UTC"));
    }
}
