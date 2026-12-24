use std::process::ExitCode;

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
