//! The accounts that people have in an app, and how Hallkeep looks after them (ticket 33). `Command` in `commands`
//! flattens it. The command has a key, and a key is told nothing that the app says of an account.

use std::io::{BufRead, IsTerminal, Read, Write};
use std::time::Duration;

use clap::{Args, Subcommand};
use rustix::termios::{LocalModes, OptionalActions, SpecialCodeIndex, tcgetattr, tcsetattr};
use serde_json::{Map, Value, json};

use crate::commands::Version;
use crate::place::Place;
use crate::problem::{Exit, Problem, with_commands};
use crate::run::{ALL, Done, Said, named, notes};
use crate::server::{Ask, Server};
use crate::shown::{flag, items, pairs, quoted, text, time};

/// Bytes of a token that are read. The server takes no more.
const LONGEST_TOKEN: u64 = 4096;

/// How often, and how far apart, the look is asked for while the app's list is read. It takes seconds to minutes.
const LOOKS: u32 = 120;
const BETWEEN: Duration = Duration::from_millis(500);

#[derive(Subcommand)]
pub enum Provisioning {
    /// Have Hallkeep make, change and close the accounts that people have in an app, by SCIM 2.0.
    Provisioning {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: ProvisioningCommand,
    },
}

#[derive(Subcommand)]
pub enum ProvisioningCommand {
    /// Show whether and how an app is connected, and what waits.
    Show {
        /// The app's short name or id
        app: String,
    },
    /// Connect an app: its address for SCIM, and a token that it makes for this. The token is asked for, or read
    /// from a file, and tried at once. Nothing is done in the app before somebody has seen what it would be and
    /// said yes to it.
    Connect {
        /// The app's short name or id
        app: String,
        /// What the app's settings name as the address for SCIM. It begins with https://
        #[arg(long, value_name = "ADDRESS")]
        address: String,
        /// A file with the token, or - to read it from standard input. Without it, you are asked for it
        #[arg(long, value_name = "FILE")]
        token_file: Option<String>,
        #[command(flatten)]
        settings: Box<Settings>,
        #[command(flatten)]
        version: Version,
    },
    /// Change how an app is connected, and leave the rest as it is.
    Change {
        /// The app's short name or id
        app: String,
        /// Another address for SCIM. With another host, give the token again. At another address nothing is known
        /// of the accounts any more, and those at the one before stay as they are
        #[arg(long, value_name = "ADDRESS")]
        address: Option<String>,
        /// Ask for another token. Say with --address where it goes, also when that is the address that is kept
        #[arg(long, conflicts_with = "token_file")]
        new_token: bool,
        /// A file with another token, or - to read it from standard input. Say with --address where it goes
        #[arg(long, value_name = "FILE")]
        token_file: Option<String>,
        #[command(flatten)]
        settings: Box<Settings>,
        #[command(flatten)]
        version: Version,
    },
    /// Have Hallkeep look after the accounts in an app no more. It closes nobody's account: each stays as it is
    /// there. Without --yes it says how many, and changes nothing.
    Remove {
        /// The app's short name or id
        app: String,
        /// You have read how many accounts stay
        #[arg(long)]
        yes: bool,
        #[command(flatten)]
        version: Version,
    },
    /// Have the app's list of accounts read, and show in numbers what would be done. Nothing is changed there.
    Preview {
        /// The app's short name or id
        app: String,
        /// Show what was read last, and ask the app nothing
        #[arg(long)]
        last: bool,
    },
    /// Show who would be made, changed and closed, and what is asked about whom.
    Lines {
        /// The app's short name or id
        app: String,
        /// Only one kind, as the numbers count them: asks, delete, delete_at_once, make, match, change, turn_off,
        /// fits, not_told, address_taken, stays, of_others or of_nobody
        #[arg(long, value_name = "KIND")]
        kind: Option<String>,
        /// The id of a preview. Without it, the last one
        #[arg(long, value_name = "ID")]
        preview: Option<String>,
    },
    /// Say yes to what a preview shows, as a whole. Without --yes it says what that covers, and changes nothing.
    /// From the first yes on, Hallkeep looks after the accounts in the app.
    Agree {
        /// The app's short name or id
        app: String,
        /// The id of the preview that you have read. Needed with --yes
        #[arg(long, value_name = "ID", required_if_eq("yes", "true"))]
        preview: Option<String>,
        /// What is deleted for good, which takes a yes of its own
        #[arg(long)]
        deletions: bool,
        /// You have read what it covers
        #[arg(long)]
        yes: bool,
    },
    /// Say whose the workspace at the app is. Until somebody has said that it is this organization's alone, a
    /// person is asked about each account whose person loses the app, and none is deleted.
    Workspace {
        /// The app's short name or id
        app: String,
        #[command(flatten)]
        whose: Whose,
        /// With --own: how many accounts that closes, as you have read it. Without it you are told, and nothing
        /// is said
        #[arg(long, value_name = "NUMBER", requires = "own")]
        closes: Option<u32>,
        #[command(flatten)]
        version: Version,
    },
    /// Have what the app refused, or what was tried for a day and given up, tried again. It allows nothing that was
    /// not allowed before.
    Again {
        /// The app's short name or id
        app: String,
    },
    /// List whose accounts wait for a person, and what a yes would mean.
    Waiting {
        /// The app's short name or id
        app: String,
    },
    /// Say yes to the accounts of some people, by name. Without --yes it shows what each yes would mean and the
    /// command that says it, and changes nothing.
    Answer {
        /// The app's short name or id
        app: String,
        /// Their email address or id. With --yes, each as the command without it printed it
        #[arg(value_name = "PERSON", required = true)]
        people: Vec<String>,
        /// You have read what each yes means
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Args)]
#[group(required = true, multiple = false)]
pub struct Whose {
    /// Nobody outside the organization uses it. Accounts of whoever loses this app here are then turned off or
    /// deleted without asking, also if somebody outside this organization uses them
    #[arg(long)]
    own: bool,
    /// Take that back
    #[arg(long)]
    not_own: bool,
}

/// How an app is connected, beside its address and token.
#[derive(Args)]
pub struct Settings {
    /// What is done with an account that somebody should no longer have: deactivate, which turns it off, or
    /// delete. A new connection without it turns off
    #[arg(long, value_name = "WHAT")]
    closing: Option<String>,
    /// With true, the differences that are found each night are put right, and not only shown
    #[arg(long, value_name = "true|false")]
    puts_right: Option<bool>,
    /// What becomes of externalId there: kept, kept_as_made or not_kept
    #[arg(long, value_name = "WHAT", help_heading = "How the app does it")]
    external_ids: Option<String>,
    /// Whether it keeps the user name that it is sent
    #[arg(long, value_name = "true|false", help_heading = "How the app does it")]
    keeps_user_name: Option<bool>,
    /// Whether it finds an account by externalId
    #[arg(long, value_name = "true|false", help_heading = "How the app does it")]
    finds_by_external_id: Option<bool>,
    /// How it finds an account by address: standard, email or never
    #[arg(long, value_name = "WHAT", help_heading = "How the app does it")]
    finds_by_address: Option<String>,
    /// How it takes a change: patch, patch_together or put
    #[arg(long, value_name = "HOW", help_heading = "How the app does it")]
    changes: Option<String>,
    /// Whether a closed account still holds its address there
    #[arg(long, value_name = "true|false", help_heading = "How the app does it")]
    closed_holds_address: Option<bool>,
    /// Whether it has groups
    #[arg(long, value_name = "true|false", help_heading = "How the app does it")]
    groups: Option<bool>,
    /// Whether it wants application/json in place of application/scim+json
    #[arg(long, value_name = "true|false", help_heading = "How the app does it")]
    plain_json: Option<bool>,
}

impl Provisioning {
    pub(crate) fn place(&self) -> &Place {
        let Self::Provisioning { place, .. } = self;
        place
    }
}

impl ProvisioningCommand {
    fn app(&self) -> &str {
        match self {
            Self::Show { app }
            | Self::Connect { app, .. }
            | Self::Change { app, .. }
            | Self::Remove { app, .. }
            | Self::Preview { app, .. }
            | Self::Lines { app, .. }
            | Self::Agree { app, .. }
            | Self::Workspace { app, .. }
            | Self::Again { app }
            | Self::Waiting { app }
            | Self::Answer { app, .. } => app,
        }
    }
}

pub async fn run(server: &Server, command: &Provisioning) -> Done {
    let Provisioning::Provisioning { command, .. } = command;
    let app = named(command.app())?;
    let done = does(server, app, command).await;
    done.map_err(|problem| with_the_way(problem, app))
}

/// Where the server says what has to happen and names no request, the command that does it goes with it.
fn with_the_way(problem: Problem, app: &str) -> Problem {
    let more = match problem.code() {
        "app_not_provisioned" => {
            format!("\"hallkeep provisioning connect {app} --address ADDRESS\" connects it.")
        }
        "preview_outdated" => format!("\"hallkeep provisioning preview {app}\" reads them again."),
        "question_outdated" => {
            format!("\"hallkeep provisioning waiting {app}\" lists who waits now.")
        }
        "app_provisioning_stopped" => format!(
            "\"hallkeep provisioning change {app} --new-token --address ADDRESS\" gives it another token, at the address that is kept or at another one."
        ),
        _ => return problem,
    };
    problem.and(&more)
}

async fn does(server: &Server, app: &str, command: &ProvisioningCommand) -> Done {
    let at = ["apps", app, "provisioning"];
    match command {
        ProvisioningCommand::Show { .. } => {
            Ok(Said::new(server.ask(Ask::get(&at)).await?, connection))
        }
        ProvisioningCommand::Connect {
            address,
            token_file,
            settings,
            version,
            ..
        } => {
            let mut body = settings.body();
            body.insert("address".to_owned(), json!(address));
            body.insert("token".to_owned(), json!(token(token_file.as_deref())?));
            change(server, &at, body, version).await
        }
        ProvisioningCommand::Change {
            address,
            new_token,
            token_file,
            settings,
            version,
            ..
        } => {
            let mut body = settings.body();
            if let Some(address) = address {
                body.insert("address".to_owned(), json!(address));
            }
            let another_token = *new_token || token_file.is_some();
            // Said before the token is asked for: it would go to the address that is kept, whoever has saved that one.
            if another_token && address.is_none() && version.if_version.is_none() {
                let is = server.ask(Ask::get(&at)).await?;
                if let Some(kept) = is.pointer("/connection/address").and_then(Value::as_str) {
                    return Err(to_which(kept));
                }
            }
            if another_token {
                body.insert("token".to_owned(), json!(token(token_file.as_deref())?));
            }
            if body.is_empty() {
                return Err(Problem::usage(
                    "nothing_to_change",
                    "Nothing was said to change.",
                    "Give at least one, such as --closing. The same command with --help lists them.",
                ));
            }
            change(server, &at, body, version).await
        }
        ProvisioningCommand::Remove { yes, version, .. } => {
            if !yes {
                let is = server.ask(Ask::get(&at)).await?;
                if !is.pointer("/connection").is_none_or(Value::is_null) {
                    return Err(stays(&is, app));
                }
            }
            let ask = Ask::delete(&at).if_version(version.if_version);
            Ok(Said::new(server.ask(ask).await?, connection))
        }
        ProvisioningCommand::Preview { last, .. } => preview(server, app, *last).await,
        ProvisioningCommand::Lines { kind, preview, .. } => {
            let id = match preview {
                Some(id) => named(id)?.to_owned(),
                None => last_preview(server, app).await?,
            };
            let lines = ["apps", app, "provisioning", "preview", &id, "lines"];
            let all = server.list(|| Ask::get(&lines).with("kind", kind.clone()), ALL);
            let said = |all: &Value| format!("{}\n\n{NOT_TO_A_KEY}", each_line(all));
            Ok(Said::new(all.await?, said))
        }
        ProvisioningCommand::Agree {
            preview,
            deletions,
            yes,
            ..
        } => agree(server, app, preview.as_deref(), *deletions, *yes).await,
        ProvisioningCommand::Workspace {
            whose,
            closes,
            version,
            ..
        } => {
            let mut body = json!({ "own": whose.own });
            if whose.own {
                let Some(closes) = closes else {
                    return not_said(server, app).await;
                };
                body = json!({ "own": true, "closes": closes });
            }
            let workspace = ["apps", app, "provisioning", "workspace"];
            let ask = Ask::post(&workspace, body).if_version(version.if_version);
            Ok(Said::new(server.ask(ask).await?, connection))
        }
        ProvisioningCommand::Again { .. } => {
            let again = ["apps", app, "provisioning", "again"];
            let done = server.ask(Ask::post(&again, json!({}))).await?;
            Ok(Said::new(done, connection))
        }
        ProvisioningCommand::Waiting { .. } => {
            let all = waiting(server, app).await?;
            Ok(Said::new(all, |all| who_waits(all, app)))
        }
        ProvisioningCommand::Answer { people, yes, .. } => {
            if *yes {
                say_yes(server, app, people).await
            } else {
                Err(would_mean(server, app, people).await?)
            }
        }
    }
}

async fn change(server: &Server, at: &[&str], body: Map<String, Value>, version: &Version) -> Done {
    let ask = Ask::patch(at, Value::Object(body)).if_version(version.if_version);
    let changed = server.ask(ask).await.map_err(Problem::by_flags)?;
    Ok(Said::new(changed, connection))
}

impl Settings {
    /// What was given of it, as the API has it.
    fn body(&self) -> Map<String, Value> {
        let word = |given: &Option<String>| given.as_ref().map(|given| json!(given));
        let switch = |given: Option<bool>| given.map(Value::Bool);
        let of = |all: Vec<(&str, Option<Value>)>| -> Map<String, Value> {
            let all = all.into_iter();
            all.filter_map(|(name, value)| Some((name.to_owned(), value?)))
                .collect()
        };
        let ways = of(vec![
            ("external_ids", word(&self.external_ids)),
            ("keeps_user_name", switch(self.keeps_user_name)),
            ("finds_by_external_id", switch(self.finds_by_external_id)),
            ("finds_by_address", word(&self.finds_by_address)),
            ("changes", word(&self.changes)),
            ("closed_holds_address", switch(self.closed_holds_address)),
            ("groups", switch(self.groups)),
            ("plain_json", switch(self.plain_json)),
        ]);
        of(vec![
            ("closing", word(&self.closing)),
            ("puts_right", switch(self.puts_right)),
            ("ways", (!ways.is_empty()).then(|| ways.into())),
        ])
    }
}

/// The token from a file, or typed at the terminal. It is never an argument, which whoever else is on this machine
/// could read among the running programs.
fn token(file: Option<&str>) -> Result<String, Problem> {
    let read = match file {
        Some(file) => token_in(file)?,
        None => token_typed()?,
    };
    of_the_app(read.trim())
}

/// What was given, unless a secret of Hallkeep's own is in it, such as from the file that keeps a key: the app would be
/// handed it.
fn of_the_app(given: &str) -> Result<String, Problem> {
    let between = |c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if given.split(between).any(|part| part.starts_with("hk_")) {
        return Err(Problem::usage(
            "token_wrong",
            "What was given has a key or another secret of Hallkeep's own in it, which an app must not get. Nothing was sent.",
            "Give the token that the app makes for this, in its settings for SCIM.",
        ));
    }
    Ok(given.to_owned())
}

const GIVE_A_FILE: &str =
    "Give --token-file a file with the token in it, or - and the token on standard input.";

fn token_in(file: &str) -> Result<String, Problem> {
    let mut read = String::new();
    let done = if file == "-" {
        std::io::stdin()
            .take(LONGEST_TOKEN + 2)
            .read_to_string(&mut read)
    } else {
        std::fs::File::open(file)
            .and_then(|opened| opened.take(LONGEST_TOKEN + 2).read_to_string(&mut read))
    };
    done.map_err(|error| {
        Problem::usage(
            "file_unreadable",
            format!(
                "The token could not be read ({}). Nothing was sent.",
                error.kind()
            ),
            GIVE_A_FILE,
        )
    })?;
    Ok(read)
}

fn token_typed() -> Result<String, Problem> {
    let stdin = std::io::stdin();
    if !stdin.is_terminal() {
        return Err(Problem::usage(
            "token_not_given",
            "No token was given, and there is no terminal to ask for one at. Nothing was sent.",
            GIVE_A_FILE,
        ));
    }
    let failed = |_| {
        Problem::new(
            Exit::Failed,
            "terminal_failed",
            "This terminal cannot be asked for a token. Nothing was sent.",
            GIVE_A_FILE,
        )
    };
    let before = tcgetattr(&stdin).map_err(failed)?;
    let mut quiet = before.clone();
    // Nothing is shown, a long token comes whole, and Ctrl-C comes as a letter, so that the terminal is put back.
    quiet
        .local_modes
        .remove(LocalModes::ECHO | LocalModes::ICANON | LocalModes::ISIG);
    quiet.special_codes[SpecialCodeIndex::VMIN] = 1;
    quiet.special_codes[SpecialCodeIndex::VTIME] = 0;
    tcsetattr(&stdin, OptionalActions::Drain, &quiet).map_err(failed)?;
    let _ = write!(std::io::stderr(), "The token, which is not shown: ");
    let typed = typed_line(stdin.lock());
    // What was typed after the line is thrown away: the shell would show it, keep it and run it.
    let _ = tcsetattr(&stdin, OptionalActions::Flush, &before);
    let _ = writeln!(std::io::stderr());
    typed
}

/// One line as it is typed where the terminal does nothing with it.
fn typed_line(from: impl BufRead) -> Result<String, Problem> {
    let given_up = || {
        Problem::usage(
            "token_not_given",
            "No token was given. Nothing was sent.",
            GIVE_A_FILE,
        )
    };
    let mut typed = Vec::new();
    for byte in from.bytes().take(LONGEST_TOKEN as usize + 2) {
        match byte.map_err(|_| given_up())? {
            // Such as the end of a line that was copied before the token. The token is still to come.
            b'\r' | b'\n' if typed.is_empty() => {}
            b'\r' | b'\n' => break,
            // Ctrl-C and Ctrl-D.
            3 | 4 => return Err(given_up()),
            8 | 127 => {
                typed.pop();
            }
            other => typed.push(other),
        }
    }
    String::from_utf8(typed).map_err(|_| given_up())
}

/// What is said of an app that is connected, or is not.
fn connection(is: &Value) -> String {
    let title = text(is, "/app/title");
    if is.pointer("/connection").is_none_or(Value::is_null) {
        let said = notes(is);
        let is_said = items(is, "/notes")
            .iter()
            .any(|note| text(note, "/code") == "app_not_provisioned");
        if is_said {
            return said.trim_start().to_owned();
        }
        return format!("Hallkeep does not look after the accounts in {title}.{said}");
    }
    let first = match text(is, "/state").as_str() {
        "setting_up" => format!("{title} is connected, and nothing is done there yet."),
        "on" => format!("Hallkeep looks after the accounts in {title}."),
        "new_token" => format!("{title} has another token."),
        "stopped" => format!("Nothing more is asked of {title}."),
        other => format!("{title}: {other}."),
    };
    let either = |at, yes: &str, no: &str| {
        let said = if flag(is, at) { yes } else { no };
        said.to_owned()
    };
    let closing = match text(is, "/connection/closing").as_str() {
        "delete" => format!(
            "deletes it, at most {} in a day without a word",
            text(is, "/deletions_in_a_day")
        ),
        _ => "turns it off".to_owned(),
    };
    let about = pairs(&[
        ("Address", text(is, "/connection/address")),
        ("Whoever loses the app", closing),
        (
            "Differences found at night",
            either("/connection/puts_right", "are put right", "are shown"),
        ),
        (
            "Workspace",
            either(
                "/own_workspace",
                "this organization's alone",
                "not said whose",
            ),
        ),
        ("Accounts known of", text(is, "/known")),
        ("Waiting for a yes", text(is, "/waiting")),
        ("Being done", text(is, "/being_done")),
        ("Version", text(is, "/version")),
    ]);
    let way = |at: &str| {
        let value = is.pointer(&format!("/connection/ways/{at}"));
        match value.and_then(Value::as_bool) {
            Some(value) => value.to_string(),
            None => text(is, &format!("/connection/ways/{at}")),
        }
    };
    let ways = pairs(&[
        ("--external-ids", way("external_ids")),
        ("--keeps-user-name", way("keeps_user_name")),
        ("--finds-by-external-id", way("finds_by_external_id")),
        ("--finds-by-address", way("finds_by_address")),
        ("--changes", way("changes")),
        ("--closed-holds-address", way("closed_holds_address")),
        ("--groups", way("groups")),
        ("--plain-json", way("plain_json")),
    ]);
    format!(
        "{first}\n\n{about}\n\nHow the app does it:\n{ways}{}",
        notes(is)
    )
}

/// Why nothing is removed before whoever typed it has read how many accounts stay.
fn stays(is: &Value, app: &str) -> Problem {
    let title = text(is, "/app/title");
    let whose = match text(is, "/known").as_str() {
        "0" => {
            format!("Hallkeep knows of no account in {title} yet. The address and the token go.")
        }
        known => {
            let people = if known == "1" { "person" } else { "people" };
            format!(
                "Hallkeep knows of accounts of {known} {people} in {title}. They stay as they are there, and nothing here can close them afterwards, also when their person leaves, unless the app is connected again."
            )
        }
    };
    Problem::usage(
        "not_sure",
        format!("Nothing was changed. {whose}"),
        format!("If that is what you want: \"hallkeep provisioning remove {app} --yes\"."),
    )
}

/// What it closes to say that the workspace is the organization's alone, in the server's words, with the command
/// that says it.
async fn not_said(server: &Server, app: &str) -> Done {
    let is = server.ask(Ask::get(&["apps", app, "provisioning"])).await?;
    if is.pointer("/connection").is_none_or(Value::is_null) {
        return Err(Problem::new(
            Exit::Conflict,
            "app_not_provisioned",
            "Hallkeep does not look after the accounts in this app.",
            "",
        ));
    }
    // It can be said by someone whose word does not count for accounts of owners, and then an owner still has it to say.
    let not_said = ["workspace_not_said", "owners_accounts_wait"];
    let note = items(&is, "/notes")
        .iter()
        .find(|note| not_said.contains(&text(note, "/code").as_str()));
    let Some(note) = note else {
        return Ok(Said::new(is, |_| {
            "It is said already that this workspace is this organization's alone.".to_owned()
        }));
    };
    let closes = text(&is, "/closed_when_said");
    let mut fix = with_commands(&text(note, "/fix"));
    // Where accounts of owners wait and saying it here would close none, no number is named: an owner who says it is
    // told theirs.
    let is_for_another = text(note, "/code") == "owners_accounts_wait"
        && closes == "0"
        && text(&is, "/waiting_for_owner") != "0";
    if !is_for_another {
        fix = fix.replace("--own\"", &format!("--own --closes {closes}\""));
    }
    Err(Problem::usage(
        "not_sure",
        format!("Nothing was said. {}", text(note, "/detail")),
        fix,
    ))
}

fn to_which(kept: &str) -> Problem {
    Problem::usage(
        "address_not_said",
        format!(
            "A new token goes to an address, and this does not say which. The one that is kept is {kept}. Nothing was sent there or saved."
        ),
        "Where that is the one you mean, give it with --address.",
    )
}

async fn preview(server: &Server, app: &str, last: bool) -> Done {
    let at = ["apps", app, "provisioning", "preview"];
    if !last {
        server.ask(Ask::post(&at, json!({}))).await?;
    }
    let mut look = server.ask(Ask::get(&at)).await?;
    if !last {
        for _ in 0..LOOKS {
            // What went wrong is told at once, and tried again by the server.
            let is_read = look.pointer("/under_way").is_none_or(Value::is_null);
            if is_read || !text(&look, "/under_way/trouble").is_empty() {
                break;
            }
            tokio::time::sleep(BETWEEN).await;
            look = server.ask(Ask::get(&at)).await?;
        }
    }
    Ok(Said::new(look, |look| numbers(look, app)))
}

/// Each kind of line, with what it is in a list of numbers and in one of people.
const KINDS: &[(&str, &str, &str)] = &[
    (
        "asks",
        "Asked about, one by one",
        "somebody has to say whose account it is",
    ),
    (
        "delete",
        "Deleted for good, by a yes of its own",
        "deleted for good",
    ),
    (
        "delete_at_once",
        "Deleted without a yes",
        "deleted without a yes",
    ),
    ("make", "Made", "an account is made"),
    ("match", "Taken as theirs", "the account becomes theirs"),
    ("change", "Changed", "the account is changed"),
    ("turn_off", "Turned off", "the account is turned off"),
    ("fits", "As it should be", "as it should be"),
    (
        "not_told",
        "Not told of, having shown no address",
        "nothing is done, and an account that they have stays as it was: they have not shown that the address is theirs",
    ),
    (
        "address_taken",
        "Address taken by an account that is not theirs",
        "nothing is done: an account that is not theirs has their address. Give it its own address in the app, or them another one here",
    ),
    (
        "stays",
        "Left as it is, as they still have the app",
        "left as it is: they still have the app",
    ),
    (
        "of_others",
        "Of somebody here, and left alone",
        "left alone",
    ),
    (
        "of_nobody",
        "Of nobody here, and never touched",
        "never touched",
    ),
];

/// What a yes to the whole of a preview covers.
const USUAL: &[&str] = &["make", "match", "change", "turn_off"];

fn count(preview: &Value, kind: &str) -> u64 {
    let count = preview.pointer(&format!("/counts/{kind}"));
    count.and_then(Value::as_u64).unwrap_or_default()
}

fn counted(preview: &Value, kinds: &[&str]) -> Vec<(&'static str, String)> {
    let all = KINDS.iter().filter(|(kind, ..)| kinds.contains(kind));
    all.filter(|(kind, ..)| count(preview, kind) > 0)
        .map(|(kind, words, _)| (*words, count(preview, kind).to_string()))
        .collect()
}

/// Of how many of these kinds somebody had said that the account is not theirs, where there are any.
fn denied(preview: &Value, kinds: &[&str]) -> Option<String> {
    let many = |kind: &&str| {
        let many = preview.pointer(&format!("/said_not_theirs/{kind}"));
        many.and_then(Value::as_u64).unwrap_or(0)
    };
    let all: u64 = kinds.iter().map(many).sum();
    (all > 0).then(|| {
        format!(
            "Of {all} of those that take a yes, somebody has said that the account is not theirs. A yes takes that back."
        )
    })
}

/// The last look at an app's accounts, in numbers.
fn numbers(look: &Value, app: &str) -> String {
    let mut said = Vec::new();
    if !look.pointer("/under_way").is_none_or(Value::is_null) {
        let since = time(look, "/under_way/since");
        let trouble = text(look, "/under_way/trouble");
        said.push(if trouble.is_empty() {
            format!(
                "The app's list is being read since {since}. \"hallkeep provisioning preview {app} --last\" shows it once it is read."
            )
        } else {
            format!(
                "The app's list is not read yet, and it is tried again by itself. The last time: {trouble} \"hallkeep provisioning preview {app}\" has it tried now."
            )
        });
    }
    if !look.pointer("/ended").is_none_or(Value::is_null) {
        said.push(format!(
            "The app's list could not be read, and it was tried for the last time at {}: {} \"hallkeep provisioning preview {app}\" asks for it again.",
            time(look, "/ended/at"),
            text(look, "/ended/why")
        ));
    }
    let Some(last) = look.pointer("/last").filter(|last| !last.is_null()) else {
        if said.is_empty() {
            said.push(format!(
                "The accounts in this app were not read, or that is more than a week ago. \"hallkeep provisioning preview {app}\" reads them."
            ));
        }
        return said.join("\n\n");
    };
    let all: Vec<_> = KINDS.iter().map(|(kind, ..)| *kind).collect();
    let counts = counted(last, &all);
    let counts = if counts.is_empty() {
        "  Nobody and no account.".to_owned()
    } else {
        pairs(&counts)
    };
    said.push(format!("As read {}:\n{counts}", time(last, "/made_at")));
    let unread = text(last, "/unread");
    if unread != "0" {
        said.push(format!(
            "The app counts {unread} accounts that it does not show. Nobody new gets one while there are any, since they may have one already."
        ));
    }
    let left_out = text(last, "/left_out");
    if left_out != "0" {
        said.push(format!(
            "{left_out} accounts that are known are not in the app's list."
        ));
    }
    let has = |at: &str| !last.pointer(at).is_none_or(Value::is_null);
    // What had its yes already is not asked about any more.
    let still_asked: Vec<_> = match (has("/agreed_at"), has("/deletions_agreed_at")) {
        (false, _) => ["asks", "delete"].iter().chain(USUAL).copied().collect(),
        (true, false) => vec!["delete"],
        (true, true) => Vec::new(),
    };
    said.extend(denied(last, &still_asked));
    let id = text(last, "/id");
    said.push(if last.pointer("/agreed_at").is_none_or(Value::is_null) {
        format!(
            "Who is who: \"hallkeep provisioning lines {app}\". Until {} a yes can be said to it: \"hallkeep provisioning agree {app} --preview {id}\" says what it covers.",
            time(last, "/good_until")
        )
    } else {
        let mut said = format!(
            "A yes was said to it at {}. Who is who: \"hallkeep provisioning lines {app}\".",
            time(last, "/agreed_at")
        );
        if count(last, "delete") > 0 {
            if last
                .pointer("/deletions_agreed_at")
                .is_none_or(Value::is_null)
            {
                said.push_str(&format!(
                    " What is deleted for good takes its own yes: \"hallkeep provisioning agree {app} --preview {id} --deletions\" names them."
                ));
            } else {
                said.push_str(&format!(
                    " A yes to its deletions was said at {}.",
                    time(last, "/deletions_agreed_at")
                ));
            }
        }
        said
    });
    said.join("\n\n")
}

/// The id of the last preview.
async fn last_preview(server: &Server, app: &str) -> Result<String, Problem> {
    let look = server
        .ask(Ask::get(&["apps", app, "provisioning", "preview"]))
        .await?;
    let id = text(&look, "/last/id");
    if id.is_empty() {
        return Err(Problem::new(
            Exit::NotFound,
            "no_preview",
            "The accounts in this app were not read, or that is more than a week ago.",
            format!("\"hallkeep provisioning preview {app}\" reads them."),
        ));
    }
    Ok(named(&id)?.to_owned())
}

async fn agree(
    server: &Server,
    app: &str,
    preview: Option<&str>,
    deletions: bool,
    yes: bool,
) -> Done {
    let looked = ["apps", app, "provisioning", "preview"];
    if let (true, Some(id)) = (yes, preview) {
        let part = if deletions { "deletions" } else { "usual" };
        let at = ["apps", app, "provisioning", "preview", named(id)?, "yes"];
        // The server would only call the preview outdated, and a new one would lead back here.
        if deletions {
            let look = server.ask(Ask::get(&looked)).await?;
            let last = look.pointer("/last").filter(|last| text(last, "/id") == id);
            if let Some(no) = last.and_then(|last| no_yes_to_deletions(last, app)) {
                return Err(no);
            }
        }
        let ask = Ask::post(&at, json!({ "part": part }));
        return Ok(Said::new(server.ask(ask).await?, |_| {
            format!(
                "A yes is said. Hallkeep does it now, which takes from seconds to minutes. \"hallkeep provisioning show {app}\" says how much is still being done, and who waits."
            )
        }));
    }
    let id = match preview {
        Some(id) => named(id)?.to_owned(),
        None => last_preview(server, app).await?,
    };
    let look = server.ask(Ask::get(&looked)).await?;
    let last = look.pointer("/last").filter(|last| text(last, "/id") == id);
    let Some(last) = last else {
        return Err(Problem::new(
            Exit::Conflict,
            "preview_outdated",
            "This is not the preview that is there now. Nothing was changed.",
            "",
        ));
    };
    if let Some(no) = deletions.then(|| no_yes_to_deletions(last, app)).flatten() {
        return Err(no);
    }
    let covers = if deletions {
        counted(last, &["delete"])
    } else {
        counted(last, USUAL)
    };
    let covers = if covers.is_empty() {
        "  Nobody and no account.".to_owned()
    } else {
        pairs(&covers)
    };
    let mut below = format!("A yes to it covers:\n{covers}");
    let part: &[&str] = if deletions { &["delete"] } else { USUAL };
    if let Some(denied) = denied(last, part) {
        below.push_str(&format!("\n\n{denied}"));
    }
    if deletions {
        let lines = ["apps", app, "provisioning", "preview", &id, "lines"];
        let deleted = server.list(|| Ask::get(&lines).with("kind", Some("delete")), ALL);
        let deleted = deleted.await?;
        if !items(&deleted, "/items").is_empty() {
            below.push_str(&format!(
                "\n\nThese are deleted for good, with whatever the app deletes along with them:\n\n{}",
                each_line(&deleted)
            ));
        }
    } else {
        let others = counted(last, &["asks", "delete", "delete_at_once"]);
        if !others.is_empty() {
            below.push_str(&format!("\n\nIt does not cover:\n{}", pairs(&others)));
        }
        if count(last, "asks") > 0 {
            below.push_str(&format!(
                "\n\n\"hallkeep provisioning waiting {app}\" lists who is asked about, once a yes is said."
            ));
        }
        if count(last, "delete") > 0 {
            below.push_str(
                "\n\nWhat is deleted takes a yes of its own, which can be said after this one.",
            );
        }
    }
    let part = if deletions { " --deletions" } else { "" };
    let problem = Problem::usage(
        "not_sure",
        "Nothing was changed.",
        format!(
            "If that is what you want: \"hallkeep provisioning agree {app} --preview {id}{part} --yes\"."
        ),
    );
    Err(problem.naming("preview", vec![last.clone()], below))
}

/// Why a yes to what a preview deletes cannot be said now. `None` when it can.
fn no_yes_to_deletions(last: &Value, app: &str) -> Option<Problem> {
    let (code, why, what_now) = if count(last, "delete") == 0 {
        (
            "nothing_to_delete",
            "Nothing in this preview is deleted for good. Nothing was changed.".to_owned(),
            String::new(),
        )
    } else if last.pointer("/agreed_at").is_none_or(Value::is_null) {
        let id = text(last, "/id");
        (
            "other_yes_first",
            "What is deleted for good takes its own yes, after the yes to the rest, which has not been said. Nothing was changed."
                .to_owned(),
            format!(
                "\"hallkeep provisioning agree {app} --preview {id}\" says what that one covers."
            ),
        )
    } else if !last
        .pointer("/deletions_agreed_at")
        .is_none_or(Value::is_null)
    {
        let at = time(last, "/deletions_agreed_at");
        (
            "deletions_agreed",
            format!("A yes to its deletions was said at {at}. Nothing was changed."),
            String::new(),
        )
    } else {
        return None;
    };
    Some(Problem::new(Exit::Conflict, code, why, what_now))
}

fn names(value: &Value, at: &str) -> String {
    let all: Vec<_> = items(value, at)
        .iter()
        .map(|one| quoted(one, "/name"))
        .collect();
    all.join(" and ")
}

/// Somebody, by their name and the address that is shown of them.
fn somebody(line: &Value) -> String {
    let address = text(line, "/address");
    let name = quoted(line, "/person/name");
    // Whoever has no address that is shown is named by the id, which `answer` takes.
    if address.is_empty() {
        format!("{name} ({})", text(line, "/person/id"))
    } else {
        format!("{name} <{address}>")
    }
}

/// What a key is not told. Whoever uses this command is one: it is shown who and what would be done, and nothing
/// that the app says.
const NOT_TO_A_KEY: &str =
    "What the app says of an account is shown to people, and to no key, so it is not here.";

fn under(first: String, more: &[String]) -> String {
    let more = more.iter().map(|line| format!("\n  {line}"));
    format!("{first}{}", more.collect::<String>())
}

/// With whom else a line has to do.
fn with_whom(line: &Value) -> Option<String> {
    let others = names(line, "/others");
    (!others.is_empty()).then(|| format!("It has to do with {others} too."))
}

fn each_line(all: &Value) -> String {
    let all = items(all, "/items");
    if all.is_empty() {
        return "There is nothing of that kind to list. Accounts that are nobody's here are only counted."
            .to_owned();
    }
    let lines = all.iter().map(|line| {
        let kind = text(line, "/kind");
        let what = KINDS.iter().find(|(one, ..)| *one == kind);
        let what = what.map_or(kind.as_str(), |(.., words)| *words);
        let denied = flag(line, "/said_not_theirs").then(|| {
            "Somebody has said that the account is not theirs. A yes takes that back.".to_owned()
        });
        let more: Vec<_> = with_whom(line).into_iter().chain(denied).collect();
        under(format!("{}: {what}", somebody(line)), &more)
    });
    lines.collect::<Vec<_>>().join("\n")
}

async fn waiting(server: &Server, app: &str) -> Result<Value, Problem> {
    let at = ["apps", app, "provisioning", "waiting"];
    server.list(|| Ask::get(&at), ALL).await
}

/// What a yes to somebody's account means, and nothing where nobody can say it here.
fn meaning(one: &Value) -> Option<String> {
    let had_by = quoted(one, "/had_by/name");
    Some(match text(one, "/answer").as_str() {
        "theirs" => "The account is theirs, with all addresses that are in it, and is kept as it should be from now on.".to_owned(),
        "take_over" if had_by.is_empty() => "The account becomes theirs, though it has an id from another system.".to_owned(),
        "take_over" => format!("The account becomes theirs, though it was {had_by}'s, who has left."),
        "hand_over" => format!("The account goes from {had_by} to them, and {had_by} has it no more."),
        "turn_off" => "The account is theirs, and is turned off.".to_owned(),
        "delete" => "The account is theirs, and is deleted for good.".to_owned(),
        _ => return None,
    })
}

/// Somebody who waits, with all that is known of it.
fn one_waiting(one: &Value) -> String {
    let mut more = Vec::new();
    more.push(match meaning(one) {
        Some(meaning) => format!("A yes: {meaning}"),
        None => "Nobody can say yes to this here.".to_owned(),
    });
    let why = text(one, "/step/why/detail");
    if !why.is_empty() {
        more.push(format!("{why} {}", text(one, "/step/why/fix")));
    }
    if meaning(one).is_some() && !flag(one, "/may_answer") {
        more.push(format!(
            "A yes takes the role {}.",
            text(one, "/needs_role")
        ));
    }
    if flag(one, "/said_not_theirs") {
        more.push(
            "Somebody has said that the account is not theirs. A yes takes that back.".to_owned(),
        );
    }
    if flag(one, "/alone") {
        more.push("It takes a yes by itself.".to_owned());
    }
    more.extend(with_whom(one));
    if !one.pointer("/lost").is_none_or(Value::is_null) {
        let by = quoted(one, "/lost/by");
        let by = if by.is_empty() {
            String::new()
        } else {
            format!(" by {by}")
        };
        let group = text(one, "/lost/group");
        let group = if group.is_empty() {
            String::new()
        } else {
            format!(", with the group {group}")
        };
        more.push(format!(
            "Lost the app at {}{by}: {}{group}.",
            time(one, "/lost/at"),
            text(one, "/lost/kind")
        ));
    }
    let first = format!("{}, since {}", somebody(one), time(one, "/since"));
    under(first, &more)
}

fn who_waits(all: &Value, app: &str) -> String {
    let all = items(all, "/items");
    if all.is_empty() {
        return "Nobody's account waits for a person.".to_owned();
    }
    let each: Vec<_> = all.iter().map(one_waiting).collect();
    format!(
        "{}\n\n{NOT_TO_A_KEY} A person who allows your yes is shown the account.\n\nTo say yes, give the address or id of one or more: \"hallkeep provisioning answer {app} PERSON\" says what it means first.",
        each.join("\n\n")
    )
}

/// What a yes to these would mean, with the commands that say it. Nothing is changed.
async fn would_mean(server: &Server, app: &str, people: &[String]) -> Result<Problem, Problem> {
    let all = waiting(server, app).await?;
    let mut wanted: Vec<&Value> = Vec::new();
    for person in people {
        let person = person.split(':').next().unwrap_or_default().trim();
        let found = items(&all, "/items").iter().find(|one| {
            text(one, "/person/id") == person || text(one, "/address").eq_ignore_ascii_case(person)
        });
        let Some(found) = found else {
            return Err(Problem::new(
                Exit::NotFound,
                "not_waiting",
                "Nobody's account waits for one of them. Nothing was changed.",
                format!("\"hallkeep provisioning waiting {app}\" lists who waits."),
            ));
        };
        if !wanted.contains(&found) {
            wanted.push(found);
        }
    }
    let mut each: Vec<_> = wanted.iter().map(|one| one_waiting(one)).collect();
    if wanted
        .iter()
        .any(|one| one.pointer("/step").is_none_or(Value::is_null))
    {
        each.push(NOT_TO_A_KEY.to_owned());
    }
    let below = each.join("\n\n");
    let taken = |one: &&Value| meaning(one).is_some() && flag(one, "/may_answer");
    let records: Vec<_> = wanted.iter().map(|one| (*one).clone()).collect();
    if !wanted.iter().all(taken) {
        let problem = Problem::new(
            Exit::Refused,
            "no_yes_here",
            "You cannot say yes to all of these. Nothing was changed.",
            "What stands below says who can, or what has to be done first. Name only those that you can.",
        );
        return Ok(problem.naming("accounts", records, below));
    }
    // One command for all that are asked the same, and one for each that goes by itself.
    let mut commands: Vec<(String, String)> = Vec::new();
    for one in &wanted {
        let pair = format!("{}:{}", named(&text(one, "/person/id"))?, plain(one)?);
        let same = if flag(one, "/alone") {
            pair.clone()
        } else {
            text(one, "/answer")
        };
        match commands.iter_mut().find(|(kind, _)| *kind == same) {
            Some((_, pairs)) => {
                pairs.push(' ');
                pairs.push_str(&pair);
            }
            None => commands.push((same, pair)),
        }
    }
    let commands: Vec<_> = commands
        .iter()
        .map(|(_, people)| format!("\"hallkeep provisioning answer {app} {people} --yes\""))
        .collect();
    let asked = |answer: &str| {
        let all = wanted.iter();
        all.filter(|one| text(one, "/answer") == answer).count()
    };
    let (off, gone, many) = (asked("turn_off"), asked("delete"), wanted.len());
    let closes = match (off, gone) {
        (0, 0) => "None is closed by it.".to_owned(),
        _ => format!("It turns off {off} and deletes {gone} for good."),
    };
    let problem = Problem::usage(
        "not_sure",
        format!(
            "Nothing was changed. This is a yes to {many} {}. {closes}",
            if many == 1 { "account" } else { "accounts" },
        ),
        format!("If that is what you want: {}.", commands.join(" and ")),
    );
    Ok(problem.naming("accounts", records, below))
}

/// The print of the question, which goes into a command as it is.
fn plain(one: &Value) -> Result<String, Problem> {
    let read = text(one, "/read");
    let is_one = !read.is_empty()
        && read
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if is_one {
        return Ok(read);
    }
    Err(Problem::new(
        Exit::Failed,
        "not_hallkeep",
        "The server answered with something that no Hallkeep sends.",
        "Check the address of the server.",
    ))
}

async fn say_yes(server: &Server, app: &str, people: &[String]) -> Done {
    let accounts: Option<Vec<_>> = people
        .iter()
        .map(|one| {
            let (person, read) = one.split_once(':')?;
            Some(json!({ "person": person, "read": read }))
        })
        .collect();
    let Some(accounts) = accounts else {
        return Err(Problem::usage(
            "not_read",
            "A yes is to what you have read. Nothing was changed.",
            format!(
                "Run \"hallkeep provisioning answer {app} PERSON\" without --yes, and then the command that it prints."
            ),
        ));
    };
    let at = ["apps", app, "provisioning", "waiting", "yes"];
    let ask = Ask::post(&at, json!({ "accounts": accounts }));
    Ok(Said::new(server.ask(ask).await?, |said| {
        let many = text(said, "/agreed");
        format!(
            "A yes is said to {many} {}. Hallkeep does it now. \"hallkeep provisioning waiting {app}\" lists who still waits.",
            if many == "1" { "account" } else { "accounts" }
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_token_is_read_to_the_end_of_its_line() {
        assert_eq!(typed_line(&b"abc\x7fd\nmore"[..]).unwrap(), "abd");
        assert_eq!(typed_line(&b"abc\r"[..]).unwrap(), "abc");
        assert_eq!(typed_line(&b"\r\n\nabc\n"[..]).unwrap(), "abc");
        for given_up in [&b"ab\x03"[..], b"\x04", b"\n\x03"] {
            assert!(typed_line(given_up).is_err());
        }
    }

    /// A yes to such a line takes back what a person said of the account, so it is said before.
    #[test]
    fn a_line_says_that_somebody_said_the_account_is_not_theirs() {
        let line = |is_denied: bool| {
            let line = json!({ "kind": "asks", "person": { "name": "Robin Vega" }, "address": "robin@example.com",
                "others": [], "said_not_theirs": is_denied });
            each_line(&json!({ "items": [line] }))
        };
        assert!(
            line(true).contains("is not theirs. A yes takes that back."),
            "{}",
            line(true)
        );
        assert!(!line(false).contains("not theirs"), "{}", line(false));
    }

    /// So is how many there are, before a yes to many at once, and of whoever waits.
    #[test]
    fn a_yes_to_many_says_first_how_many_were_said_to_be_not_theirs() {
        let shown = |agreed: Value, deletions: Value| {
            let last = json!({
                "id": "p1", "counts": { "delete": 40, "match": 9 }, "unread": 0, "left_out": 0,
                "said_not_theirs": { "delete": 3, "match": 2, "address_taken": 7 },
                "made_at": "2026-01-01T10:00:00Z", "good_until": "2026-01-01T11:00:00Z",
                "agreed_at": agreed, "deletions_agreed_at": deletions,
            });
            numbers(&json!({ "last": last }), "notes")
        };
        let said_at = || json!("2026-01-01T10:05:00Z");
        let has = |said: &str, many: u32| said.contains(&format!("Of {many} of those"));
        assert!(has(&shown(Value::Null, Value::Null), 5));
        assert!(has(&shown(said_at(), Value::Null), 3));
        assert!(!shown(said_at(), said_at()).contains("not theirs"));
        let last = json!({ "said_not_theirs": { "delete": 3, "match": 2 } });
        assert!(has(&denied(&last, USUAL).unwrap(), 2));
        assert!(has(&denied(&last, &["delete"]).unwrap(), 3));
        assert_eq!(denied(&json!({}), USUAL), None);

        let waits = |is_denied: bool| {
            one_waiting(
                &json!({ "person": { "name": "Robin Vega" }, "answer": "delete",
                "said_not_theirs": is_denied, "others": [], "since": "2027-01-10T09:30:00Z" }),
            )
        };
        assert!(waits(true).contains("is not theirs. A yes takes that back."));
        assert!(!waits(false).contains("not theirs"));
    }

    /// Where nobody can say yes, what there is to do is in the reason.
    #[test]
    fn whoever_waits_for_no_yes_is_listed_with_why() {
        let line = json!({ "person": { "name": "Robin Vega" }, "address": "robin@example.com",
            "since": "2027-01-10T09:30:00Z", "others": [],
            "step": { "why": { "detail": "They have not shown it.", "fix": "They can." } } });
        let listed = who_waits(&json!({ "items": [line] }), "notes");
        assert!(
            listed.contains("Nobody can say yes to this here."),
            "{listed}"
        );
        assert!(
            listed.contains("They have not shown it. They can."),
            "{listed}"
        );
    }

    #[test]
    fn a_secret_of_hallkeeps_own_is_never_the_token_of_an_app() {
        for given in [
            "hk_key_abc",
            "Bearer hk_key_abc",
            "HALLKEEP_KEY=hk_key_abc",
            "a-token\nhk_app_abc",
            "{\"token\":\"hk_session_abc\"}",
        ] {
            let said = of_the_app(given).unwrap_err();
            assert_eq!(said.code(), "token_wrong", "{given}");
            assert!(!format!("{said:?}").contains("_abc"), "{said:?}");
        }
        for given in ["a-token-of-the-app", "xoxp-thk_1", "ab/cd+ef=="] {
            assert_eq!(of_the_app(given).unwrap(), given);
        }
    }

    #[test]
    fn a_yes_to_deletions_is_offered_only_when_it_can_be_said() {
        let preview = |delete: u32, agreed: Value, deletions: Value| {
            json!({
                "id": "p1", "counts": { "delete": delete }, "unread": 0, "left_out": 0,
                "made_at": "2026-01-01T10:00:00Z", "good_until": "2026-01-01T11:00:00Z",
                "agreed_at": agreed, "deletions_agreed_at": deletions,
            })
        };
        let said_at = || json!("2026-01-01T10:05:00Z");
        let why = |last| no_yes_to_deletions(&last, "notes").map(|no| no.code().to_owned());
        let early = preview(2, Value::Null, Value::Null);
        assert_eq!(why(early).as_deref(), Some("other_yes_first"));
        assert_eq!(why(preview(2, said_at(), Value::Null)), None);
        let done = preview(2, said_at(), said_at());
        assert_eq!(why(done.clone()).as_deref(), Some("deletions_agreed"));
        let none = preview(0, said_at(), Value::Null);
        assert_eq!(why(none).as_deref(), Some("nothing_to_delete"));

        let shown =
            |agreed, deletions| numbers(&json!({ "last": preview(2, agreed, deletions) }), "notes");
        assert!(!shown(Value::Null, Value::Null).contains("--deletions"));
        assert!(shown(said_at(), Value::Null).contains("--preview p1 --deletions"));
        let after = shown(said_at(), said_at());
        assert!(!after.contains("--deletions"), "{after}");
        assert!(after.contains("A yes to its deletions was said"), "{after}");
    }
}
