//! Inviting people, changing and ending memberships, and the organization's own mail server. Its
//! commands stand beside the others: `Command` and `PersonCommand` in `commands` flatten those of here.

use std::io::Read;
use std::path::Path;

use clap::Subcommand;
use serde_json::{Value, json};

use crate::commands::Once;
use crate::departures::{before, departure, ticked};
use crate::organization::{ItsVersion, given, some_of};
use crate::place::Place;
use crate::problem::{Exit, Problem, with_commands};
use crate::run::{ALL, Done, Said, group_names, named, notes, person_among, person_id, whoever};
use crate::server::{Ask, Server};
use crate::shown::{items, joined, pairs, table, text, time};

#[derive(Subcommand)]
pub enum People {
    /// Invitations that were made, and what became of them. "hallkeep person invite" makes one.
    Invitation {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: InvitationCommand,
    },
    /// The mail server that the organization's invitations go through.
    Mail {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: MailCommand,
    },
}

/// What is done to a person, beside the rest of `PersonCommand`.
#[derive(Subcommand)]
pub enum Membership {
    /// Invite somebody by a link, which works once and for seven days. It is sent to them when there is a
    /// mail server.
    Invite {
        /// Their email address
        address: String,
        /// What to call them until they say it themselves
        #[arg(long)]
        name: Option<String>,
        /// What they become inside Hallkeep, up to your own role: owner, admin, helper, auditor or
        /// member. Without it, member
        #[arg(long)]
        role: Option<String>,
        /// A group they come into: its short name or id. Repeat it for more
        #[arg(long = "group", value_name = "GROUP")]
        groups: Vec<String>,
        /// An app they can open once they join: its short name or id. Only in a customer of an app, and only that
        /// app
        #[arg(long)]
        app: Option<String>,
        /// Send no letter. A person passes the link on
        #[arg(long)]
        by_hand: bool,
        /// Print the link for you to pass on. Whoever has it can join, so this waits until a person allows
        /// it
        #[arg(long)]
        hand_me_the_link: bool,
        #[command(flatten)]
        once: Once,
    },
    /// Change the names and the address that the organization shows of a person.
    Change {
        /// Their email address or id
        person: String,
        #[arg(long, help = "What they are called")]
        name: Option<String>,
        /// Another email address. It proves nothing about whose it is
        #[arg(long)]
        address: Option<String>,
        /// Their first name, for apps that take the first and the last name apart. With empty text they
        /// have none
        #[arg(long, value_name = "NAME")]
        given_name: Option<String>,
        /// Their last name, as the first
        #[arg(long, value_name = "NAME")]
        family_name: Option<String>,
        #[command(flatten)]
        version: ItsVersion,
    },
    /// End a person's place in the organization. As a member of it they keep no access to its apps, and every
    /// sign-in of theirs to them ends. An app that does not listen for sign-outs, or uses SAML, is told nothing: if
    /// they are in it, they stay in until it ends that itself. Without --yes it shows what would end, and changes
    /// nothing.
    End {
        /// Their email address or id
        person: String,
        /// You have looked at what ends with it
        #[arg(long)]
        yes: bool,
        /// Not now but then, with its date and time zone, such as 2027-01-31T18:00:00+01:00. Hallkeep begins
        /// to end it at that time, in your name; many at one moment take longer. Nobody tells them
        #[arg(long, value_name = "TIME")]
        on: Option<String>,
    },
    /// Take back the date on which a person was to leave.
    Stay {
        /// Their email address or id
        person: String,
    },
    /// Show the report on somebody who left: what ended, whether each app was told, and what is left to do.
    Departure {
        /// Their email address or id
        person: String,
        /// They have not left. Show what would end if they did
        #[arg(long)]
        before: bool,
    },
    /// Tick a line of the report on somebody who left, once it is done: such as an account that you removed in
    /// an app. It changes nothing but the report, which says who ticked it.
    Tick {
        /// Their email address or id
        person: String,
        /// The line, as the report has it
        line: String,
    },
    /// Take back the tick of a line of the report on somebody who left.
    Untick {
        /// Their email address or id
        person: String,
        /// The line, as the report has it
        line: String,
    },
}

#[derive(Subcommand)]
pub enum InvitationCommand {
    /// List them.
    List {
        /// Only those that are open, accepted, ended or expired
        #[arg(long)]
        state: Option<String>,
        /// Only those to this email address
        #[arg(long)]
        address: Option<String>,
    },
    /// Show one, with what became of its letter.
    Show {
        /// Its id, or the email address it is for
        invitation: String,
    },
    /// Make a new link for the same person. The one before stops working.
    SendAgain {
        /// Its id, or the email address it is for
        invitation: String,
        /// Send no letter. A person passes the link on
        #[arg(long)]
        by_hand: bool,
        /// Print the link for you to pass on. Whoever has it can join, so this waits until a person allows
        /// it
        #[arg(long)]
        hand_me_the_link: bool,
    },
    /// End one, so that its link stops working.
    End {
        /// Its id, or the email address it is for
        invitation: String,
    },
}

#[derive(Subcommand)]
pub enum MailCommand {
    /// Show how invitations are sent.
    Show,
    /// Name a mail server of the organization's own, or change what is given of it.
    Change {
        /// Its name, such as smtp.example.com
        #[arg(long)]
        host: Option<String>,
        /// 25, 465, 587 or 2525. Without it, the usual one
        #[arg(long)]
        port: Option<u16>,
        /// tls, starttls or none. Without it, tls
        #[arg(long, value_name = "HOW")]
        security: Option<String>,
        /// What the mail server knows Hallkeep by. Empty text takes the login and its password away
        #[arg(long, value_name = "NAME")]
        login: Option<String>,
        /// A file with the password in it, or - to read it from standard input
        #[arg(long, value_name = "FILE")]
        password_file: Option<String>,
        /// The address that letters come from
        #[arg(long, value_name = "ADDRESS")]
        sender: Option<String>,
        /// The name that they come from
        #[arg(long, value_name = "NAME")]
        sender_name: Option<String>,
        #[command(flatten)]
        version: ItsVersion,
    },
    /// Send a letter through it now, and say what is wrong when it does not go.
    Test {
        /// An address whose mail you can read
        address: String,
    },
    /// Remove it, with its password. Letters then go through the one of whoever runs Hallkeep.
    Remove {
        #[command(flatten)]
        version: ItsVersion,
    },
}

impl People {
    pub(crate) fn place(&self) -> &Place {
        match self {
            Self::Invitation { place, .. } | Self::Mail { place, .. } => place,
        }
    }
}

pub async fn run(server: &Server, command: &People) -> Done {
    match command {
        People::Invitation { command, .. } => invitation(server, command).await,
        People::Mail { command, .. } => mail(server, command).await,
    }
}

pub(crate) async fn membership(server: &Server, command: &Membership) -> Done {
    match command {
        Membership::Invite {
            address,
            name,
            role,
            groups,
            app,
            by_hand,
            hand_me_the_link,
            once,
        } => {
            let body = [
                ("address", Some(json!(address))),
                ("name", given(name)),
                ("role", given(role)),
                ("groups", (!groups.is_empty()).then(|| json!(groups))),
                ("app", given(app)),
                ("send", by_hand.then_some(json!(false))),
                ("hand_me_the_link", hand_me_the_link.then_some(json!(true))),
            ];
            let ask = Ask::post(&["invitations"], some_of(body, "")?);
            let ask = ask.once(once.idempotency_key.as_deref());
            Ok(Said::new(server.ask(ask).await?, invited))
        }
        Membership::Change {
            person,
            name,
            address,
            given_name,
            family_name,
            version,
        } => {
            let body = [
                ("name", given(name)),
                ("address", given(address)),
                ("given_name", given(given_name)),
                ("family_name", given(family_name)),
            ];
            let body = some_of(body, "--name")?;
            let id = person_id(server, person).await?;
            let ask = Ask::patch(&["people", &id], body).if_version(version.if_version);
            let changed = server.ask(ask).await.map_err(Problem::by_flags)?;
            Ok(Said::new(changed, |person| {
                let [name, address, version] =
                    ["/name", "/address", "/version"].map(|at| text(person, at));
                let parts = [("First name", "/given_name"), ("Last name", "/family_name")];
                let parts: String = parts
                    .iter()
                    .map(|(what, at)| {
                        let part = text(person, at);
                        let part = if part.is_empty() { "none" } else { &part };
                        format!(" {what}: {part}.")
                    })
                    .collect();
                format!(
                    "They are {name} with the address {address} now, at version {version}.{parts}{}",
                    notes(person)
                )
            }))
        }
        Membership::End {
            person,
            yes,
            on: Some(on),
        } => leaves_on(server, person, on, *yes).await,
        Membership::Stay { person } => {
            let id = person_id(server, person).await?;
            let ask = Ask::delete(&["people", &id, "leaving"]);
            Ok(Said::new(server.ask(ask).await?, |date| {
                format!(
                    "They stay. They were to leave on {}, and that date is gone.",
                    time(date, "/at")
                )
            }))
        }
        Membership::End {
            person,
            yes,
            on: None,
        } => {
            let id = person_id(server, person).await?;
            if !yes {
                let would = server.ask(before(&id)).await?;
                return Err(Problem::new(
                    Exit::Usage,
                    "not_sure",
                    "Nothing was changed.",
                    "If that is what you want, say so with --yes.",
                )
                .with_departure(would));
            }
            let ask = Ask::delete(&["people", &id]);
            Ok(Said::new(server.ask(ask).await?, departure))
        }
        Membership::Departure {
            person,
            before: true,
        } => {
            let id = person_id(server, person).await?;
            Ok(Said::new(server.ask(before(&id)).await?, departure))
        }
        Membership::Departure { person, .. } => {
            let id = person_among(server, person, true).await?;
            let ask = Ask::get(&["people", &id, "departure"]);
            Ok(Said::new(server.ask(ask).await?, departure))
        }
        Membership::Tick { person, line } => {
            let id = person_among(server, person, true).await?;
            let body = json!({ "line": line });
            let ask = Ask::put(&["people", &id, "departure", "ticks"], body);
            Ok(Said::new(server.ask(ask).await?, |line| {
                format!("{} is ticked: {}.", text(line, "/line"), ticked(line))
            }))
        }
        Membership::Untick { person, line } => {
            let id = person_among(server, person, true).await?;
            let ask = Ask::delete(&["people", &id, "departure", "ticks"]).with("line", Some(line));
            Ok(Said::new(server.ask(ask).await?, |line| {
                format!("{} is not ticked any more.", text(line, "/line"))
            }))
        }
    }
}

/// Sets the date on which somebody leaves. Without `yes` it says what would end then, and who can read the date.
async fn leaves_on(server: &Server, person: &str, on: &str, yes: bool) -> Done {
    let id = person_id(server, person).await?;
    let who = server.ask(Ask::get(&["people", &id])).await?;
    // The date that they have already, if any, and whoever set it.
    let was = time(&who, "/leaving/at");
    let was = (!was.is_empty()).then(|| format!("{was}, set {}", whoever(&who, "/leaving/by")));
    if !yes {
        let would = server.ask(before(&id)).await?;
        let roles = joined(&who, "/roles", "");
        let to_leave = was.map_or_else(String::new, |was| {
            format!(
                " {} is to leave on {was}, and this takes its place.",
                text(&who, "/name")
            )
        });
        // Whoever has a role here reads people and the log, so also their own date.
        let sees = if roles.is_empty() || roles == "member" {
            String::new()
        } else {
            format!(
                " {} has the role {roles} here and can see this date. Without --on they leave now.",
                text(&who, "/name")
            )
        };
        return Err(Problem::new(
            Exit::Usage,
            "not_sure",
            format!("Nothing was changed. What would end is what they have today; what they get until then ends too.{to_leave}{sees}"),
            "If that is what you want, say so with --yes.",
        )
        .with_departure(would));
    }
    let ask = Ask::put(&["people", &id, "leaving"], json!({ "at": on }));
    let set = server.ask(ask).await.map_err(Problem::by_flags)?;
    Ok(Said::new(set, move |date| {
        let instead = was
            .as_ref()
            .map_or_else(String::new, |was| format!(", instead of {was}"));
        format!(
            "They leave on {}{instead}. Until then nothing of theirs changes, and nobody tells them. The end begins then, and takes longer where many leave at one moment. To take it back: \"hallkeep person stay {id}\".",
            time(date, "/at")
        )
    }))
}

/// An invitation that was just made, with its link when that is to be passed on.
fn invited(made: &Value) -> String {
    let link = text(made, "/link");
    let link = if link.is_empty() {
        link
    } else {
        format!("\n\n  {link}")
    };
    let app = text(made, "/app/title");
    let app = if app.is_empty() {
        app
    } else {
        format!(" They can open {app} once they join.")
    };
    format!(
        "{} is invited as {}, until {}.{app}{link}{}",
        text(made, "/address"),
        text(made, "/role"),
        time(made, "/expires_at"),
        notes(made)
    )
}

/// The id of an invitation that is named by itself or by the address it is for. Of several, the one that
/// is open, and otherwise the newest.
async fn invitation_id(server: &Server, sent: &str) -> Result<String, Problem> {
    let sent = sent.trim();
    if !sent.contains('@') {
        return Ok(named(sent)?.to_owned());
    }
    let ask = || Ask::get(&["invitations"]).with("address", Some(sent));
    let found = server.list(ask, ALL).await?;
    let found = items(&found, "/items").iter();
    let is_open = |one: &Value| matches!(&*text(one, "/state"), "open" | "suspended");
    let best = found.max_by_key(|one| (is_open(one), text(one, "/created_at")));
    best.map(|one| text(one, "/id")).ok_or_else(|| {
        Problem::new(
            Exit::NotFound,
            "invitation_not_found",
            "There is no invitation to this email address.",
            "\"hallkeep invitation list\" shows those there are, and \"hallkeep person invite\" makes one.",
        )
    })
}

async fn invitation(server: &Server, command: &InvitationCommand) -> Done {
    match command {
        InvitationCommand::List { state, address } => {
            let ask = || {
                Ask::get(&["invitations"])
                    .with("state", state.as_ref())
                    .with("address", address.as_ref())
            };
            Ok(Said::new(server.list(ask, ALL).await?, |list| {
                let rows: Vec<_> = items(list, "/items")
                    .iter()
                    .map(|one| {
                        [
                            text(one, "/address"),
                            text(one, "/role"),
                            text(one, "/state"),
                            letter(one),
                            time(one, "/expires_at"),
                            text(one, "/id"),
                        ]
                    })
                    .collect();
                if rows.is_empty() {
                    return "No invitation fits.".to_owned();
                }
                table(["ADDRESS", "ROLE", "STATE", "LETTER", "UNTIL", "ID"], rows)
            }))
        }
        InvitationCommand::Show { invitation } => {
            let id = invitation_id(server, invitation).await?;
            let one = server.ask(Ask::get(&["invitations", &id])).await?;
            Ok(Said::new(one, about_invitation))
        }
        InvitationCommand::SendAgain {
            invitation,
            by_hand,
            hand_me_the_link,
        } => {
            let id = invitation_id(server, invitation).await?;
            let body = match (by_hand, hand_me_the_link) {
                (_, true) => json!({ "hand_me_the_link": true }),
                (true, false) => json!({ "send": false }),
                (false, false) => json!({}),
            };
            let ask = Ask::post(&["invitations", &id, "send-again"], body);
            Ok(Said::new(server.ask(ask).await?, invited))
        }
        InvitationCommand::End { invitation } => {
            let id = invitation_id(server, invitation).await?;
            let one = server.ask(Ask::delete(&["invitations", &id])).await?;
            Ok(Said::new(one, |one| {
                format!(
                    "The invitation of {} does not work any more.",
                    text(one, "/address")
                )
            }))
        }
    }
}

/// What became of the letter, in a word or two.
fn letter(one: &Value) -> String {
    match text(one, "/letter/state").as_str() {
        "" => "by hand".to_owned(),
        "not_sent" => "not sent".to_owned(),
        "waiting" if !text(one, "/letter/why").is_empty() => "is tried again".to_owned(),
        state => state.to_owned(),
    }
}

fn about_invitation(one: &Value) -> String {
    let groups = Some(group_names(one)).filter(|groups| !groups.is_empty());
    let mut about = vec![
        ("State", text(one, "/state")),
        ("Why", with_commands(&text(one, "/why"))),
        ("Role", text(one, "/role")),
        ("Groups", groups.unwrap_or_else(|| "none".to_owned())),
        ("Letter", letter(one)),
        ("Why", with_commands(&text(one, "/letter/why"))),
        ("Until", time(one, "/expires_at")),
        ("Id", text(one, "/id")),
    ];
    // Each stands under what it is about, when there is one.
    about.retain(|(name, why)| *name != "Why" || !why.is_empty());
    format!("{}\n{}", text(one, "/address"), pairs(&about))
}

/// The password from a file, so that nobody on this machine sees it among the running programs.
fn password_in(file: &str) -> Result<String, Problem> {
    let mut password = String::new();
    let read = if file == "-" {
        std::io::stdin().read_to_string(&mut password)
    } else {
        std::fs::File::open(Path::new(file)).and_then(|mut file| file.read_to_string(&mut password))
    };
    read.map_err(|error| {
        Problem::usage(
            "file_unreadable",
            format!(
                "The password could not be read ({}). Nothing was sent.",
                error.kind()
            ),
            "Give --password-file a file with the password in it, or - and the password on standard input.",
        )
    })?;
    // An editor ends the last line, and that is not of the password.
    Ok(password.trim_end_matches(['\r', '\n']).to_owned())
}

async fn mail(server: &Server, command: &MailCommand) -> Done {
    let ask = match command {
        MailCommand::Show => Ask::get(&["mail"]),
        MailCommand::Change {
            host,
            port,
            security,
            login,
            password_file,
            sender,
            sender_name,
            version,
        } => {
            let password = password_file.as_deref().map(password_in).transpose()?;
            // Nothing at all is how a flag says that it is to go.
            let login = login.as_deref().map(str::trim);
            let body = [
                ("host", given(host)),
                ("port", port.map(|port| json!(port))),
                ("security", given(security)),
                (
                    "login",
                    login.map(|login| json!((!login.is_empty()).then_some(login))),
                ),
                ("password", given(&password)),
                ("sender", given(sender)),
                ("sender_name", given(sender_name)),
            ];
            Ask::patch(&["mail"], some_of(body, "--host")?).if_version(version.if_version)
        }
        MailCommand::Test { address } => return test(server, address).await,
        MailCommand::Remove { version } => Ask::delete(&["mail"]).if_version(version.if_version),
    };
    Ok(Said::new(server.ask(ask).await?, about_mail))
}

fn about_mail(mail: &Value) -> String {
    match text(mail, "/through").as_str() {
        "own" => {}
        "installation" => {
            return "Invitations go through the mail server of whoever runs Hallkeep. The organization has none of its own.".to_owned();
        }
        _ => {
            return "Hallkeep has no mail server, so whoever invites somebody gets the link to pass on. Name one of the organization's own with \"hallkeep mail change --host HOST --sender ADDRESS\".".to_owned();
        }
    }
    let login = Some(text(mail, "/server/login")).filter(|login| !login.is_empty());
    let from = match text(mail, "/server/sender_name") {
        name if name.is_empty() => text(mail, "/server/sender"),
        name => format!("{name}, {}", text(mail, "/server/sender")),
    };
    let about = pairs(&[
        ("Host", text(mail, "/server/host")),
        ("Port", text(mail, "/server/port")),
        ("Security", text(mail, "/server/security")),
        ("Login", login.unwrap_or_else(|| "none".to_owned())),
        ("Letters from", from),
        ("Version", text(mail, "/version")),
    ]);
    format!(
        "Invitations go through the organization's own mail server.\n{about}{}\n\nTry it with \"hallkeep mail test ADDRESS\".",
        notes(mail)
    )
}

/// One that is not sent is a failure of this command, though the server answered well.
async fn test(server: &Server, address: &str) -> Done {
    let ask = Ask::post(&["mail", "test"], json!({ "address": address }));
    let tested = server.ask(ask).await?;
    if tested.pointer("/sent") != Some(&json!(true)) {
        let [code, detail, fix] =
            ["/reason/code", "/reason/detail", "/reason/fix"].map(|at| text(&tested, at));
        return Err(Problem::new(
            Exit::Failed,
            &code,
            detail,
            with_commands(&fix),
        ));
    }
    Ok(Said::new(tested, |_| {
        "The mail server took the letter. Look whether it arrives, also where unwanted mail goes."
            .to_owned()
    }))
}
