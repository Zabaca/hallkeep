//! The `hallkeep` program. It wires the other crates together: the server with its routes over the
//! store, the commands run on the server's own machine, and those of `cli`. It may use every crate
//! of ours, and none of them uses it.

use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[cfg(not(panic = "unwind"))]
compile_error!("one bad request would end the program: build with panic = \"unwind\"");

/// A login server for a company's people and for the apps it builds.
#[derive(Parser)]
#[command(name = "hallkeep", version, arg_required_else_help = true)]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Bring the database up to date, for when Hallkeep's own login may not
    Migrate {
        /// Where the database is, such as postgres://name:password@host:5432/database
        #[arg(long, env = "HALLKEEP_DATABASE_URL", hide_env_values = true)]
        database_url: String,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    match Arguments::parse().command {
        Command::Migrate { database_url } => migrate(&database_url).await,
    }
}

async fn migrate(database_url: &str) -> ExitCode {
    match hallkeep_store::migrate(database_url).await {
        Ok(0) => println!("The database was up to date."),
        Ok(1) => println!("The database is up to date. 1 migration was applied."),
        Ok(steps) => println!("The database is up to date. {steps} migrations were applied."),
        Err(error) => {
            eprintln!("hallkeep: {error} [{}]", error.code());
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
