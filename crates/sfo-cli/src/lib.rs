//! Library modul CLI `sfo` untuk Smart File Organizer & Duplicate Finder.

pub mod cli;
pub mod runner;

pub use cli::{Cli, Commands, OutputFormat};
pub use runner::{
    run_cli, EXIT_ERROR, EXIT_INVALID_INPUT, EXIT_OK, EXIT_PARTIAL_FAILURE,
    EXIT_SAFETY_OR_CONFIRMATION,
};
