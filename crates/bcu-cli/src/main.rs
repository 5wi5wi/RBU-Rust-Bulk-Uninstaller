#![forbid(unsafe_code)]

mod cli;
mod commands;
mod context;
mod csv;
mod exit;
mod output;

use std::process::ExitCode;

use clap::Parser;

use crate::cli::Cli;
use crate::context::Context;
use crate::exit::ExitStatus;

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let code = error.exit_code();
            let _ = error.print();
            return ExitCode::from(code as u8);
        }
    };

    let context = Context::new();
    for (folder, error) in &context.known_folder_failures {
        eprintln!(
            "warning: could not resolve {:?} known folder: {}",
            folder, error.message
        );
    }

    match commands::run(cli.command, &context) {
        Ok(status) => ExitCode::from(status.code()),
        Err(error) => {
            if error.usage {
                eprintln!("error: {}", error.message);
                ExitCode::from(ExitStatus::Usage.code())
            } else if error.json {
                let text = format!("{}\n", serde_json::json!({ "error": error.message }));
                let _ = output::print_text(&text);
                ExitCode::from(ExitStatus::Failure.code())
            } else {
                eprintln!("error: {}", error.message);
                ExitCode::from(ExitStatus::Failure.code())
            }
        }
    }
}
