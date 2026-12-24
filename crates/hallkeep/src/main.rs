//! The `hallkeep` program. It wires the other crates together: the server with its routes over the
//! store, the commands run on the server's own machine, and those of `cli`. It may use every crate
//! of ours, and none of them uses it.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use tokio::runtime::Runtime;

mod config;
mod key_ring;
mod keys;
mod links;
mod serve;
mod server;

use config::{AddressSetting, DatabaseSetting, ServeSettings};

#[cfg(not(panic = "unwind"))]
compile_error!("one bad request would end the program: build with panic = \"unwind\"");

/// A login server for a company's people and for the apps it builds.
#[derive(Parser)]
#[command(name = "hallkeep", version)]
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
}

#[derive(Subcommand)]
enum KeyRingCommand {
    /// Write a new key ring to a file that does not exist yet.
    New { file: PathBuf },
}

fn main() -> ExitCode {
    let arguments = Arguments::parse();
    let done = match Runtime::new() {
        Ok(runtime) => {
            let done = runtime.block_on(run(arguments.command));
            // A name that is still being looked up would keep the program until it is found.
            runtime.shutdown_background();
            done
        }
        Err(error) => Err(format!("this machine does not let it start: {error}")),
    };
    // Whoever ran this may have stopped reading. What was done stays done, so that is no failure,
    // and `println!` would panic.
    match done {
        Ok(said) => {
            let _ = writeln!(io::stdout(), "{said}");
            ExitCode::SUCCESS
        }
        Err(problem) => {
            let _ = writeln!(io::stderr(), "hallkeep: {problem}");
            ExitCode::FAILURE
        }
    }
}

async fn run(command: Command) -> Result<String, String> {
    match command {
        Command::KeyRing(KeyRingCommand::New { file }) => key_ring::new(&file),
        Command::Serve(settings) => serve::serve(&settings).await,
        Command::Migrate(database) => migrate(&database).await,
        Command::SetupLink { database, address } => links::setup_link(&database, &address).await,
        Command::RecoverOwner { database, address } => {
            links::recover_owner(&database, address.as_deref()).await
        }
    }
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
