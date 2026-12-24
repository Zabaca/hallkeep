//! The `hallkeep` program. It wires the other crates together: the server with its routes over the
//! store, the commands run on the server's own machine, and those of `cli`. It may use every crate
//! of ours, and none of them uses it.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

mod key_ring;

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
    /// Bring the database up to date, for when Hallkeep's own login may not.
    Migrate {
        /// Where the database is, such as postgres://name:password@host:5432/database
        #[arg(long, env = "HALLKEEP_DATABASE_URL", hide_env_values = true)]
        database_url: String,
    },
}

#[derive(Subcommand)]
enum KeyRingCommand {
    /// Write a new key ring to a file that does not exist yet.
    New { file: PathBuf },
}

#[tokio::main]
async fn main() -> ExitCode {
    let done = match Arguments::parse().command {
        Command::KeyRing(KeyRingCommand::New { file }) => key_ring::new(&file),
        Command::Migrate { database_url } => migrate(&database_url).await,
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

async fn migrate(database_url: &str) -> Result<String, String> {
    match hallkeep_store::migrate(database_url).await {
        Ok(0) => Ok("The database was up to date.".to_owned()),
        Ok(1) => Ok("The database is up to date. 1 migration was applied.".to_owned()),
        Ok(steps) => Ok(format!(
            "The database is up to date. {steps} migrations were applied."
        )),
        Err(error) => Err(format!("{error} [{}]", error.code())),
    }
}
