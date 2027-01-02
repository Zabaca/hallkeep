//! Inviting people, changing and ending memberships, and the organization's own mail server. Its
//! commands stand beside the others: `Command` and `PersonCommand` in `commands` flatten those of here.

use std::collections::HashSet;
use std::io::Read;
use std::path::Path;

use clap::Subcommand;
use hallkeep_core::MOST_ENDED_AT_ONCE;
use serde_json::{Value, json};

use crate::commands::Once;
use crate::departures::{before, departure, ticked};
use crate::organization::{ItsVersion, given, some_of};
use crate::place::Place;
use crate::problem::{Exit, Problem, with_commands};
use crate::run::{ALL, Done, Said, group_names, named, notes, person_among, person_id, whoever};
use crate::server::{Ask, Server};
use crate::shown::{called, items, joined, pairs, quoted, table, text, time};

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
    /// End a person's place in the organization, or that of several at once. As a member of it they keep
    /// no access to its apps, and every sign-in of theirs to them ends. An app that does not listen for
    /// sign-outs, or uses SAML, is told nothing: if they are in it, they stay in until it ends that itself.
    /// Without --yes it shows what would end, and changes nothing. Several, at most 50, are all ended or
    /// none: every one that is refused is named. You leave by yourself, not in a list of others.
    End {
        /// Their email address or id. Give more than one to end them together
        #[arg(value_name = "PERSON", required_unless_present = "from")]
        persons: Vec<String>,
        /// A file with more of them, one a line, or - to read it from standard input
        #[arg(long, value_name = "FILE")]
        from: Option<String>,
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
        /// 25, 465, 587 or 2525. Without it, the usual one where no mail server was named before, and otherwise the
        /// one that is there
        #[arg(long)]
        port: Option<u16>,
        /// tls, starttls or none. Without it, tls
        #[arg(long, value_name = "HOW")]
        security: Option<String>,
        /// What the mail server knows Hallkeep by. Empty text takes the login and its password away
        #[arg(long, value_name = "NAME")]
        login: Option<String>,
        /// A file with the password in it, or - to read it from standard input. It needs --host and --port beside
        /// it, or --if-version, which say for which mail server it is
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
                let name = quoted(person, "/name");
                let [address, version] = ["/address", "/version"].map(|at| text(person, at));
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
            persons,
            from,
            yes,
            on,
        } => {
            let people = those_named(persons, from.as_deref())?;
            match (people.as_slice(), on) {
                ([person], Some(on)) => leaves_on(server, person, on, *yes).await,
                ([person], None) => leaves_now(server, person, *yes).await,
                (several, on) => several_leave(server, several, on.as_deref(), *yes).await,
            }
        }
        Membership::Stay { person } => {
            let id = person_id(server, person).await?;
            let ask = Ask::delete(&["people", &id, "leaving"]);
            Ok(Said::new(server.ask(ask).await?, stays))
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

/// The date that was taken back, and whose it was.
fn stays(date: &Value) -> String {
    format!(
        "They stay. They were to leave on {}, set {}, and that date is gone.",
        time(date, "/at"),
        whoever(date, "/by")
    )
}

async fn leaves_now(server: &Server, person: &str, yes: bool) -> Done {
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

/// Those who were named, by themselves and in a file with one a line, each once.
fn those_named(persons: &[String], from: Option<&str>) -> Result<Vec<String>, Problem> {
    let mut people: Vec<String> = persons.iter().map(|one| one.trim().to_owned()).collect();
    if let Some(file) = from {
        let text = text_in(file, "The list")?;
        people.extend(text.lines().map(str::trim).map(str::to_owned));
    }
    let mut seen = HashSet::new();
    people.retain(|one| !one.is_empty() && seen.insert(one.to_lowercase()));
    let (detail, fix) = match people.len() {
        0 => (
            "Nobody was named. Nothing was changed.".to_owned(),
            "Give an email address or an id, or --from a file with one a line.",
        ),
        1..=MOST_ENDED_AT_ONCE => return Ok(people),
        many => (
            format!(
                "There are {many} of these, and at most {MOST_ENDED_AT_ONCE} are taken at once. Nothing was changed."
            ),
            "Give fewer at once, and the rest after that.",
        ),
    };
    Err(Problem::usage("value_wrong", detail, fix))
}

/// Whether what was refused is about the one who was named, so that the others are still looked at.
fn is_about_the_one(problem: &Problem) -> bool {
    matches!(
        problem.code(),
        "person_not_found" | "person_unclear" | "value_wrong" | "last_owner" | "role_above_own"
    )
}

/// What is said where some of those who were named are refused.
fn none_of_them(faults: Vec<Value>) -> Problem {
    // As the server answers where one is not there, and where something else stands in the way.
    let gone = faults.iter().all(|one| one["code"] == "person_not_found");
    let (exit, code) = if gone {
        (Exit::NotFound, "person_not_found")
    } else {
        (Exit::Conflict, "some_refused")
    };
    Problem::with_faults(
        exit,
        code,
        "Not all of them can be taken, so nothing was done with any.",
        "Leave those out or see to each, then give the list again.",
        faults,
    )
}

/// Ends several at once, or sets one date for them. All or none of it.
async fn several_leave(server: &Server, people: &[String], on: Option<&str>, yes: bool) -> Done {
    // Each is looked up first, and all that are refused are named at once.
    let (mut ids, mut faults) = (Vec::new(), Vec::new());
    for (at, person) in people.iter().enumerate() {
        match person_id(server, person).await {
            Ok(id) => ids.push(id),
            Err(problem) if is_about_the_one(&problem) => {
                faults.push(problem.as_fault(&format!("people[{at}]"), person));
            }
            Err(problem) => return Err(problem),
        }
    }
    if !faults.is_empty() {
        return Err(none_of_them(faults));
    }
    if !yes {
        let mut would = Vec::new();
        for (at, (id, person)) in ids.iter().zip(people).enumerate() {
            match server.ask(before(id)).await {
                Ok(report) => would.push(report),
                Err(problem) if is_about_the_one(&problem) => {
                    faults.push(problem.as_fault(&format!("people[{at}]"), person));
                }
                Err(problem) => return Err(problem),
            }
        }
        if !faults.is_empty() {
            return Err(none_of_them(faults));
        }
        let detail = match on {
            None => format!(
                "Nothing was changed. All {} leave, or none does.",
                ids.len()
            ),
            Some(_) => format!(
                "Nothing was changed. What would end is what each has today; what they get until then ends too. All {} are given the date, or none is, also one who has a date already.",
                ids.len()
            ),
        };
        return Err(Problem::new(
            Exit::Usage,
            "not_sure",
            detail,
            "If that is what you want, say so with --yes.",
        )
        .with_departure(would.into()));
    }
    let Some(on) = on else {
        let ask = Ask::post(&["departures"], json!({ "people": ids }));
        return Ok(Said::new(server.ask(ask).await?, |said| {
            let reports = items(said, "/departures").iter().map(departure);
            reports.collect::<Vec<_>>().join("\n\n")
        }));
    };
    let ask = Ask::put(&["leaving"], json!({ "people": ids, "at": on }));
    let set = server.ask(ask).await.map_err(Problem::by_flags)?;
    Ok(Said::new(set, |said| {
        let dates = items(said, "/items");
        let names: Vec<_> = dates
            .iter()
            .map(|one| quoted(one, "/person/name"))
            .collect();
        let when = dates.first().map(|one| time(one, "/date/at"));
        format!(
            "These {} leave on {}: {}. Until then nothing of theirs changes, and nobody tells them. To take one date back: \"hallkeep person stay PERSON\".",
            names.len(),
            when.unwrap_or_default(),
            names.join(", ")
        )
    }))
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
                called(&who)
            )
        });
        // Whoever has a role here reads people and the log, so also their own date.
        let sees = if roles.is_empty() || roles == "member" {
            String::new()
        } else {
            format!(
                " {} has the role {roles} here and can see this date. Without --on they leave now.",
                called(&who)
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

/// The text of a file, or of standard input for "-". Only so much of it is read.
fn text_in(file: &str, what: &str) -> Result<String, Problem> {
    const LONGEST: u64 = 64 * 1024;
    let mut text = String::new();
    let read = if file == "-" {
        std::io::stdin().take(LONGEST).read_to_string(&mut text)
    } else {
        std::fs::File::open(Path::new(file))
            .and_then(|file| file.take(LONGEST).read_to_string(&mut text))
    };
    read.map_err(|error| {
        Problem::usage(
            "file_unreadable",
            format!(
                "{what} could not be read ({}). Nothing was sent.",
                error.kind()
            ),
            "Give a file that can be read, or - and the text on standard input.",
        )
    })?;
    Ok(text)
}

/// The password from a file, so that nobody on this machine sees it among the running programs.
fn password_in(file: &str) -> Result<String, Problem> {
    let password = text_in(file, "The password")?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_that_is_taken_back_is_told_with_who_set_it() {
        for (by, told) in [
            (
                json!({ "kind": "person", "name": "Robin Vega" }),
                "person \"Robin Vega\"",
            ),
            (json!({ "kind": "operator" }), "at the machine"),
        ] {
            let said = stays(&json!({ "at": "2027-01-31T17:00:00Z", "by": by }));
            assert_eq!(
                said,
                format!(
                    "They stay. They were to leave on 2027-01-31 17:00 UTC, set {told}, and that date is gone."
                )
            );
        }
    }
}
