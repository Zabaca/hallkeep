//! The `hallkeep` program. It wires the other crates together: the server with its routes over the
//! store, the commands run on the server's own machine, and those of `cli`. It may use every crate
//! of ours, and none of them uses it.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use hallkeep_keys::KeyRing;
use tokio::signal::unix::{SignalKind, signal};
use zeroize::Zeroizing;

mod key_ring;
mod keys;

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
    /// Start Hallkeep. It looks after its keys so far, and answers no requests yet.
    ///
    /// The key ring is given as a file, or as the content of HALLKEEP_KEY_RING.
    Serve {
        /// Where the database is, such as postgres://name:password@host:5432/database
        #[arg(long, env = "HALLKEEP_DATABASE_URL", hide_env_values = true)]
        database_url: String,
        /// The file that `hallkeep key-ring new` wrote.
        #[arg(long, env = KeyRing::FILE_VARIABLE, hide_env_values = true)]
        key_ring_file: Option<PathBuf>,
    },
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
        Command::Serve {
            database_url,
            key_ring_file,
        } => serve(&database_url, key_ring_file.as_deref()).await,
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

/// Runs until it is told to stop.
async fn serve(database_url: &str, key_ring_file: Option<&Path>) -> Result<String, String> {
    tracing_subscriber::fmt().with_writer(io::stderr).init();
    let mut stop = signal(SignalKind::terminate()).map_err(|error| error.to_string())?;
    let content = std::env::var(KeyRing::VARIABLE).ok().map(Zeroizing::new);
    let content = content.as_ref().map(|content| content.as_str());
    let (opened, warning) = keys::Opened::open(database_url, key_ring_file, content)
        .await
        .map_err(|error| format!("{error} [{}]", error.code()))?;
    if let Some(warning) = warning {
        tracing::warn!(code = warning.code(), "{warning}");
    }
    tracing::info!("Hallkeep has started.");
    tokio::select! {
        () = opened.keep_signing_keys() => {}
        _ = stop.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
    Ok("Hallkeep has stopped.".to_owned())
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
