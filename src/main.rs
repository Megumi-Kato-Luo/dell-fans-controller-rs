//! Entry point for the `decfan` binary.

use std::process::ExitCode;

fn main() -> ExitCode {
    match decfan::cli::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
