//! The `hallkeep` program. It wires the other crates together: the server with its routes over the
//! store, the commands run on the server's own machine, and those of `cli`. It may use every crate
//! of ours, and none of them uses it.

use std::process::ExitCode;

#[cfg(not(panic = "unwind"))]
compile_error!("one bad request would end the program: build with panic = \"unwind\"");

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("--version") => {
            println!("hallkeep {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("hallkeep: there is nothing to run yet, only `hallkeep --version`");
            ExitCode::FAILURE
        }
    }
}
