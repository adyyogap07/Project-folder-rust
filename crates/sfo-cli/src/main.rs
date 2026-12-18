//! Binary CLI (`sfo`) untuk Smart File Organizer & Duplicate Finder (Fase 3).

use std::process::ExitCode;

use clap::Parser;
use sfo_cli::{run_cli, Cli, OutputFormat};
use sfo_core::{init_logging, LogConfig};

fn main() -> ExitCode {
    let cli = Cli::parse();

    // Jaga stdout tetap bersih untuk output skrip (JSON/CSV) dengan level log `warn` pada non-teks.
    let filter = match cli.format {
        OutputFormat::Text => "warn".to_owned(),
        OutputFormat::Json | OutputFormat::Csv => "error".to_owned(),
    };
    let _ = init_logging(&LogConfig {
        default_filter: filter,
        with_ansi: false,
    });

    run_cli(cli)
}
