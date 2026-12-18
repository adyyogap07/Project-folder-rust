//! Entry point desktop GUI untuk Smart File Organizer & Duplicate Finder.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::Result;

fn main() -> Result<()> {
    sfo_app::run()
}
