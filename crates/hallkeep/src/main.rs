//! The `hallkeep` program. It wires the other crates together: the server with its routes over the
//! store, the commands run on the server's own machine, and those of `cli`. It may use every crate
//! of ours, and none of them uses it.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::{Parser, Subcommand, ValueEnum};
use hallkeep_cli::{EXIT_CODES, Exit, Problem};
use hallkeep_keys::{RandomToken, TokenKind};
use tokio::runtime::Runtime;

mod bodies;
mod config;
mod connections;
mod ending;
mod faults;
mod forgetting;
mod hosts;
mod jobs;
mod key_ring;
mod keys;
mod links;
mod lost_keys;
mod mail;
mod memory;
mod moving;
mod outgoing;
#[cfg(test)]
mod outside_coming;
#[cfg(test)]
mod outside_customers;
#[cfg(test)]
mod outside_new;
#[cfg(test)]
mod outside_saml_coming;
#[cfg(test)]
mod outside_saml_try;
#[cfg(test)]
mod outside_try;
mod owner_key;
mod pages;
mod provisioning;
mod proxies;
mod ready;
mod records;
mod restored;
mod serve;
mod server;
mod sign_ups;
mod sockets;
#[cfg(test)]
mod strangers;

use config::{AddressSetting, DatabaseSetting, KeyRingSetting, ListenSetting, ServeSettings};
use mail::MailSettings;

#[cfg(not(panic = "unwind"))]
compile_error!("one bad request would end the program: build with panic = \"unwind\"");

/// A login server for a company's people and for the apps it builds.
#[derive(Parser)]
#[command(name = "hallkeep", version, after_help = EXIT_CODES)]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// The secret, kept outside the database, that opens what the database holds encrypted.
    #[command(subcommand)]
    KeyRing(KeyRingCommand),
    /// The key that signs what apps are told. Hallkeep makes and changes it by itself.
    #[command(subcommand)]
    SigningKey(SigningKeyCommand),
    /// Start Hallkeep. With an empty database it prints a link to set it up with.
    Serve(Box<ServeSettings>),
    /// Say whether the Hallkeep on this machine is ready to sign people in. For whatever watches over
    /// it where there is nothing else to ask with, as in a container.
    Ready(ListenSetting),
    /// Bring the database up to date, for when Hallkeep's own login may not.
    Migrate(DatabaseSetting),
    /// Print a new link to set Hallkeep up with, while that has not been done.
    SetupLink {
        #[command(flatten)]
        database: DatabaseSetting,
        #[command(flatten)]
        address: AddressSetting,
    },
    /// Print a link with which an owner who lost their passkeys makes a new one.
    RecoverOwner {
        #[command(flatten)]
        database: DatabaseSetting,
        /// The owner's email address, when there are several owners.
        #[arg(long)]
        address: Option<String>,
        /// The short name of the organization, when owners of several have the same address
        #[arg(long)]
        organization: Option<String>,
    },
    /// Say that an email address is the person's who gave it or is shown with it, because you know it. Apps
    /// are told only an address that is known to be theirs, by a letter, a code or your word. It counts in every
    /// organization, so only whoever runs Hallkeep can say it, and one that only an organization shows
    /// counts only for somebody who belongs to no other. Without --yes it says whose it would be and where
    /// the address comes from, and changes nothing.
    Vouch {
        /// The address
        address: String,
        /// The short name of an organization that they belong to, when several people have the same
        #[arg(long)]
        organization: Option<String>,
        /// You know that the address belongs to that person
        #[arg(long)]
        yes: bool,
        /// Say that it does not count as anybody's any more, whether you vouched for it or a letter
        /// showed it, and sign them out everywhere
        #[arg(long, conflicts_with_all = ["yes", "organization"])]
        take_back: bool,
        /// Answer in JSON, for programs. An error is JSON too, on standard error
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        database: DatabaseSetting,
    },
    /// Say that the database was restored from a backup, before Hallkeep serves again. All that could let somebody in with
    /// what they had when the backup was made ends: sign-ins, codes, links, keys, open invitations, signing keys. It lists
    /// what the backup cannot know, such as who has left since. Without --yes it says what would end, and changes nothing.
    /// It is refused while Hallkeep runs on this database.
    Restored {
        /// Hallkeep is stopped, the database is the restored one, and all of this is to end
        #[arg(long)]
        yes: bool,
        /// Answer in JSON, for programs. An error is JSON too, on standard error
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        database: DatabaseSetting,
    },
    /// End an organization, or bring one back. From its end nobody gets into it and its apps are off. For 30
    /// days --take-back undoes that, and then all that it had is removed. Without a name it lists those that
    /// have ended. Without --yes it says what would end, and changes nothing.
    EndOrganization {
        /// The short name of the organization
        name: Option<String>,
        /// You have taken out what is still needed, such as its audit log, and want it to end
        #[arg(long, requires = "name")]
        yes: bool,
        /// Bring it back as it was, within 30 days of its end
        #[arg(long, requires = "name", conflicts_with = "yes")]
        take_back: bool,
        /// Answer in JSON, for programs. An error is JSON too, on standard error
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        database: DatabaseSetting,
    },
    /// Take the name and the address of somebody who left an organization out of all that it keeps, for good,
    /// 30 days after they left. An owner can do it too, in the console. Without --yes it changes nothing.
    RemoveName {
        /// The short name of the organization
        organization: String,
        /// Their email address or id
        person: String,
        /// You know that this cannot be taken back
        #[arg(long)]
        yes: bool,
        /// Answer in JSON, for programs. An error is JSON too, on standard error
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        database: DatabaseSetting,
    },
    /// Send a letter through the mail server that Hallkeep's settings name, and say what is wrong when it
    /// does not go. Give it the same settings as "hallkeep serve".
    TestMail {
        /// An address whose mail you can read
        to: String,
        /// Answer in JSON, for programs. An error is JSON too, on standard error
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        mail: Box<MailSettings>,
        #[command(flatten)]
        address: AddressSetting,
    },
    /// Take the host of an app from the organization whose front check has it, so that the one it
    /// belongs to can have it. Says whose it is before it does anything.
    FreeHost {
        #[command(flatten)]
        database: DatabaseSetting,
        /// The host, such as wiki.example.com
        host: String,
        /// The short name of the organization that loses it. Nobody can open its app there any more
        #[arg(long, value_name = "ORGANIZATION")]
        from: Option<String>,
        /// The short name of the organization that the host belongs to. Nobody else can take it until its
        /// front check is there, for seven days at most
        #[arg(
            long = "for",
            value_name = "ORGANIZATION",
            conflicts_with = "for_anyone"
        )]
        keep_for: Option<String>,
        /// Keep the host for nobody. Whoever comes first has it, also the one that loses it now
        #[arg(long)]
        for_anyone: bool,
    },
    /// Print a new secret, for an app or for the proxy before one, that a configuration file refers to.
    /// It is nowhere else, and works once the file is applied.
    NewSecret {
        /// What it is for
        #[arg(value_enum)]
        kind: SecretKind,
    },
    #[command(flatten)]
    Remote(hallkeep_cli::Command<DatabaseSetting>),
}

#[derive(Clone, Copy, ValueEnum)]
enum SecretKind {
    /// What an app shows when it signs someone in, its client secret
    App,
    /// What a proxy shows that asks a front check
    Proxy,
}

#[derive(Subcommand)]
enum KeyRingCommand {
    /// Write a new key ring to a file that does not exist yet.
    New {
        file: PathBuf,
        /// Leave a file that is there as it is, and say that this went well. For whatever starts
        /// Hallkeep the same way each time
        #[arg(long)]
        if_missing: bool,
    },
    /// For when ring keys are lost for good: take everything out of the database that was encrypted with them,
    /// so that Hallkeep starts again with the key ring that you give here. Without --yes it tries every secret
    /// with that key ring, says what would stop, and changes nothing.
    Lost {
        /// The ring keys that are lost, each by the 16 letters and digits that Hallkeep calls it by
        #[arg(value_name = "RING_KEY", requires = "yes")]
        ring_keys: Vec<String>,
        /// You have looked for them everywhere, and every copy of Hallkeep is stopped
        #[arg(long, requires = "ring_keys")]
        yes: bool,
        /// Answer in JSON, for programs. An error is JSON too, on standard error
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        key_ring: KeyRingSetting,
        #[command(flatten)]
        database: DatabaseSetting,
    },
}

#[derive(Subcommand)]
enum SigningKeyCommand {
    /// Take out the signing keys that do not open, though the key ring is the right one, so that Hallkeep makes
    /// a new one. Without --yes it says what would stop, and changes nothing. One that opens always stays.
    New {
        /// The rows of the keys cannot be restored, and you want to go on without them
        #[arg(long)]
        yes: bool,
        /// Answer in JSON, for programs. An error is JSON too, on standard error
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        key_ring: KeyRingSetting,
        #[command(flatten)]
        database: DatabaseSetting,
    },
}

fn main() -> ExitCode {
    let arguments = match Arguments::try_parse() {
        Ok(arguments) => arguments,
        Err(error) => return not_understood(&error),
    };
    // The server writes its log itself.
    let is_server = matches!(arguments.command, Command::Serve(_));
    let faults = (!is_server).then(faults::Faults::listen);
    let done = match Runtime::new() {
        Ok(runtime) => {
            let done = runtime.block_on(run(arguments.command));
            // A name that is still being looked up would keep the program until it is found.
            runtime.shutdown_background();
            done
        }
        Err(error) => {
            let said = format!("this machine does not let it start: {error}");
            Err(failed(said, false))
        }
    };
    end(done.map_err(|(said, exit)| match faults {
        Some(faults) if !exit.is_answer() => (faults.after(said), exit),
        _ => (said, exit),
    }))
}

async fn run(command: Command) -> Result<String, (String, Exit)> {
    let json = matches!(
        &command,
        Command::Vouch { json: true, .. }
            | Command::EndOrganization { json: true, .. }
            | Command::RemoveName { json: true, .. }
            | Command::Restored { json: true, .. }
            | Command::TestMail { json: true, .. }
            | Command::KeyRing(KeyRingCommand::Lost { json: true, .. })
            | Command::SigningKey(SigningKeyCommand::New { json: true, .. })
    );
    let done = match command {
        Command::KeyRing(KeyRingCommand::New { file, if_missing }) => {
            key_ring::new(&file, if_missing)
        }
        Command::KeyRing(KeyRingCommand::Lost {
            ring_keys,
            yes,
            key_ring,
            database,
            ..
        }) => lost_keys::ring_lost(&database, &key_ring, &ring_keys, yes, json).await,
        Command::SigningKey(SigningKeyCommand::New {
            yes,
            key_ring,
            database,
            ..
        }) => lost_keys::signing_key_new(&database, &key_ring, yes, json).await,
        Command::Serve(settings) => serve::serve(&settings).await,
        Command::Ready(listen) => ready::ready(&listen),
        Command::Migrate(database) => migrate(&database).await,
        Command::SetupLink { database, address } => links::setup_link(&database, &address).await,
        Command::RecoverOwner {
            database,
            address,
            organization,
        } => links::recover_owner(&database, address.as_deref(), organization.as_deref()).await,
        Command::Vouch {
            address,
            take_back: true,
            database,
            ..
        } => links::take_back(&database, &address, json).await,
        Command::Vouch {
            address,
            organization,
            yes,
            database,
            ..
        } => links::vouch(&database, &address, organization.as_deref(), yes, json).await,
        Command::Restored { yes, database, .. } => restored::say(&database, yes, json).await,
        Command::EndOrganization {
            name,
            yes,
            take_back,
            database,
            ..
        } => match name.as_deref() {
            None => ending::list(&database, json).await,
            Some(name) if take_back => ending::take_back(&database, name, json).await,
            Some(name) => ending::end(&database, name, yes, json).await,
        },
        Command::RemoveName {
            organization,
            person,
            yes,
            database,
            ..
        } => forgetting::remove_name(&database, &organization, &person, yes, json).await,
        Command::TestMail {
            to, mail, address, ..
        } => mail::test(&mail, &address, &to, json).await,
        Command::FreeHost {
            database,
            host,
            from,
            keep_for,
            for_anyone,
        } => {
            let to = match keep_for.as_deref() {
                Some(name) => Some(hosts::To::Organization(name)),
                None => for_anyone.then_some(hosts::To::Anyone),
            };
            hosts::free(&database, &host, from.as_deref(), to).await
        }
        Command::NewSecret { kind } => new_secret(kind),
        Command::Remote(command) => return remote(&command).await,
    };
    done.map_err(|said| failed(said, json))
}

fn new_secret(kind: SecretKind) -> Result<String, String> {
    let kind = match kind {
        SecretKind::App => TokenKind::AppSecret,
        SecretKind::Proxy => TokenKind::ProxyKey,
    };
    let secret = RandomToken::new(kind).map_err(|error| error.to_string())?;
    Ok(secret.expose().to_owned())
}

async fn remote(
    command: &hallkeep_cli::Command<DatabaseSetting>,
) -> Result<String, (String, Exit)> {
    let json = command.json();
    let told = |problem: Problem| {
        let said = if json {
            problem.to_json()
        } else if problem.exit.is_answer() {
            problem.to_string()
        } else {
            format!("hallkeep: {problem}")
        };
        (said, problem.exit)
    };
    if let Some(asked) = command.owner_key() {
        let (new, days) = asked.map_err(told)?;
        let made = owner_key::create(new, days, json).await;
        return made.map_err(|said| failed(said, json));
    }
    if let Some(asked) = command.organization_to_create() {
        let made = links::create_organization(asked.map_err(told)?, json).await;
        return made.map_err(|said| failed(said, json));
    }
    if let Some(asked) = command.people_to_bring() {
        let (people, source) = asked.map_err(told)?;
        return moving::ask(people, &source, json).await.map_err(told);
    }
    let variable = |name: &str| std::env::var(name).ok();
    let done = hallkeep_cli::run(command, &variable).await;
    done.map_err(told)
}

/// A command at the machine itself that did not work. Its code is at the end, in brackets.
fn failed(said: String, json: bool) -> (String, Exit) {
    let (detail, code) = said
        .strip_suffix(']')
        .and_then(|said| said.rsplit_once(" ["))
        .unwrap_or((&said, "failed"));
    let exit = match code {
        "value_wrong"
        | "organization_unclear"
        | "address_unclear"
        | "not_sure"
        | "ring_key_not_named" => Exit::Usage,
        "address_not_found" | "front_check_not_found" | "organization_not_found" => Exit::NotFound,
        "agent_has_another_role"
        | "name_taken"
        | "address_taken"
        | "address_only_shown"
        | "changed_meanwhile"
        | "database_in_use"
        | "database_through_pooler"
        | "ended_too_long_ago" => Exit::Conflict,
        _ => Exit::Failed,
    };
    // One that has more to say than that is JSON already.
    if json && detail.starts_with('{') {
        (detail.to_owned(), exit)
    } else if json {
        // The first sentence says what is wrong, and the rest what to do.
        let (detail, fix) = match detail.split_once(". ") {
            Some((detail, fix)) => (format!("{detail}."), fix),
            None => (detail.to_owned(), ""),
        };
        (Problem::new(exit, code, detail, fix).to_json(), exit)
    } else {
        (format!("hallkeep: {said}"), exit)
    }
}

/// Whoever ran this may have stopped reading. What was done stays done, so that is no failure, and
/// `println!` would panic.
fn end(done: Result<String, (String, Exit)>) -> ExitCode {
    match done {
        Ok(said) => {
            if !said.is_empty() {
                let _ = writeln!(io::stdout(), "{said}");
            }
            ExitCode::SUCCESS
        }
        // It is no error, and can have a new key in it, which is for whoever reads the answer.
        Err((said, exit)) if exit.is_answer() => {
            let _ = writeln!(io::stdout(), "{said}");
            ExitCode::from(exit as u8)
        }
        Err((said, exit)) => {
            let _ = writeln!(io::stderr(), "{said}");
            ExitCode::from(exit as u8)
        }
    }
}

/// Help was asked for, or what was typed is no command. A program that asked for JSON gets that in
/// JSON too.
fn not_understood(error: &clap::Error) -> ExitCode {
    let asked = matches!(
        error.kind(),
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
    );
    if asked || !std::env::args_os().any(|argument| argument == "--json") {
        let _ = error.print();
        return ExitCode::from(if asked { 0 } else { Exit::Usage as u8 });
    }
    let said = error.to_string();
    let said = said.trim().trim_start_matches("error: ");
    let (detail, fix) = said.split_once("\n\n").unwrap_or((said, ""));
    end(Err((
        Problem::usage("usage_wrong", detail, fix).to_json(),
        Exit::Usage,
    )))
}

async fn migrate(database: &DatabaseSetting) -> Result<String, String> {
    let url = database.alone().map_err(|faults| faults.to_string())?;
    match hallkeep_store::migrate(&url).await {
        Ok(0) => Ok("The database was up to date.".to_owned()),
        Ok(1) => Ok("The database is up to date. 1 migration was applied.".to_owned()),
        Ok(steps) => Ok(format!(
            "The database is up to date. {steps} migrations were applied."
        )),
        Err(error) => Err(format!("{error} [{}]", error.code())),
    }
}
