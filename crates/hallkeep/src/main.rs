//! The `hallkeep` program. It wires the other crates together: the server with its routes over the
//! store, the commands run on the server's own machine, and those of `cli`. It may use every crate
//! of ours, and none of them uses it.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::{Parser, Subcommand};
use hallkeep_cli::{EXIT_CODES, Exit, Problem};

mod config;
mod key_ring;
mod keys;
mod links;
mod owner_key;
mod serve;
mod server;

use config::{AddressSetting, DatabaseSetting, ServeSettings};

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
    /// Start Hallkeep. With an empty database it prints a link to set it up with.
    Serve(ServeSettings),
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
    },
    #[command(flatten)]
    Remote(hallkeep_cli::Command<DatabaseSetting>),
}

#[derive(Subcommand)]
enum KeyRingCommand {
    /// Write a new key ring to a file that does not exist yet.
    New { file: PathBuf },
}

#[tokio::main]
async fn main() -> ExitCode {
    let arguments = match Arguments::try_parse() {
        Ok(arguments) => arguments,
        Err(error) => return not_understood(&error),
    };
    let done = match arguments.command {
        Command::KeyRing(KeyRingCommand::New { file }) => key_ring::new(&file),
        Command::Serve(settings) => serve::serve(&settings).await,
        Command::Migrate(database) => migrate(&database).await,
        Command::SetupLink { database, address } => links::setup_link(&database, &address).await,
        Command::RecoverOwner { database, address } => {
            links::recover_owner(&database, address.as_deref()).await
        }
        Command::Remote(command) => {
            return if let Some(new) = command.owner_key() {
                let made = owner_key::create(new, command.json()).await;
                end(made.map_err(|said| failed(said, command.json())))
            } else {
                let variable = |name: &str| std::env::var(name).ok();
                let done = hallkeep_cli::run(&command, &variable).await;
                end(done.map_err(|problem| {
                    let said = if command.json() {
                        problem.to_json()
                    } else {
                        format!("hallkeep: {problem}")
                    };
                    (said, problem.exit)
                }))
            };
        }
    };
    end(done.map_err(|said| failed(said, false)))
}

/// A command at the machine itself that did not work. Its code is at the end, in brackets.
fn failed(said: String, json: bool) -> (String, Exit) {
    if !json {
        return (format!("hallkeep: {said}"), Exit::Failed);
    }
    let (detail, code) = said
        .strip_suffix(']')
        .and_then(|said| said.rsplit_once(" ["))
        .unwrap_or((&said, "failed"));
    let problem = Problem::new(Exit::Failed, code, detail, "");
    (problem.to_json(), problem.exit)
}

/// Whoever ran this may have stopped reading. What was done stays done, so that is no failure, and
/// `println!` would panic.
fn end(done: Result<String, (String, Exit)>) -> ExitCode {
    match done {
        Ok(said) => {
            let _ = writeln!(io::stdout(), "{said}");
            ExitCode::SUCCESS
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
