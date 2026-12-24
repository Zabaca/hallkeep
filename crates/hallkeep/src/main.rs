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
}

#[derive(Subcommand)]
enum KeyRingCommand {
    /// Write a new key ring to a file that does not exist yet.
    New { file: PathBuf },
}

fn main() -> ExitCode {
    let done = match Arguments::parse().command {
        Command::KeyRing(KeyRingCommand::New { file }) => key_ring::new(&file),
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
