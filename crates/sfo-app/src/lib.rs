//! Aplikasi GUI Tauri 2 untuk Smart File Organizer & Duplicate Finder (`sfo-app`).

pub mod bridge;
pub mod commands;
pub mod state;

use std::sync::Arc;

use anyhow::Result;
use sfo_core::{init_logging, LogConfig};
use tauri::Manager;

pub use bridge::{AppBridge, DedupRequest, OrganizeRequest, ReportKind, ScanRequest};
pub use state::{
    AppSettings, AppState, BatchDto, ConfirmationInfo, DuplicateFileDto, DuplicateGroupDto,
    DuplicateSliceDto, ExecutionRecordDto, ExecutionSummaryDto, Language, OperationDto,
    PreviewRowDto, PreviewSliceDto, SimilarFileDto, SimilarGroupDto, ThemeMode, UiEvent,
    UndoFailureDto, UndoSummaryDto, DESTRUCTIVE_ACK_THRESHOLD,
};

/// Menjalankan aplikasi desktop Tauri 2.
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub fn run() -> Result<()> {
    init_logging(&LogConfig::default())?;

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("smart-file-organizer"));
            let state = Arc::new(AppState::open_in_dir(&data_dir)?);
            let bridge = AppBridge::new(state);
            app.manage(bridge);
            tracing::info!(component = "sfo-app", status = "ready", "aplikasi GUI siap");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::check_scan_warnings,
            commands::start_scan,
            commands::pause_scan,
            commands::resume_scan,
            commands::cancel_scan,
            commands::preview_organize,
            commands::get_organize_preview_slice,
            commands::toggle_organize_row,
            commands::set_all_organize_rows,
            commands::get_organize_confirmation,
            commands::execute_organize,
            commands::run_dedup,
            commands::get_duplicate_groups_slice,
            commands::set_duplicate_master,
            commands::auto_select_masters,
            commands::toggle_duplicate_trash,
            commands::get_dedup_confirmation,
            commands::execute_dedup_trash,
            commands::execute_dedup_hardlink,
            commands::find_similar_images,
            commands::check_for_updates,
            commands::list_history_batches,
            commands::get_batch_detail,
            commands::undo_batch,
            commands::get_pending_operations,
            commands::clear_history,
            commands::get_system_blacklist,
            commands::get_settings,
            commands::update_settings,
            commands::export_report_to_file,
            commands::save_profile,
            commands::load_profile,
            commands::list_profiles,
            commands::rename_profile,
            commands::delete_profile,
            commands::export_profile,
            commands::import_profile,
        ])
        .run(tauri::generate_context!())?;

    Ok(())
}
