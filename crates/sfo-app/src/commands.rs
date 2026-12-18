//! Lapisan tipis `#[tauri::command]` yang meneruskan perintah UI ke `AppBridge`
//! serta memancarkan `UiEvent` ke frontend melalui event `"sfo://event"`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::thread;

use crossbeam_channel::unbounded;
use sfo_core::{OrganizerProfile, ProfileSummary, ReportFormat, StorageWarning};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_updater::UpdaterExt;

use crate::bridge::{AppBridge, DedupRequest, OrganizeRequest, ReportKind, ScanRequest};
use crate::state::{
    AppSettings, BatchDto, ConfirmationInfo, DuplicateSliceDto, ExecutionSummaryDto, OperationDto,
    PreviewSliceDto, SimilarGroupDto, UiEvent, UndoSummaryDto,
};

/// Nama channel event Tauri untuk seluruh pembaruan dari core ke UI.
pub const SFO_EVENT_CHANNEL: &str = "sfo://event";

fn spawn_event_emitter(app: AppHandle) -> crossbeam_channel::Sender<UiEvent> {
    let (tx, rx) = unbounded::<UiEvent>();
    thread::spawn(move || {
        for ev in rx {
            let _ = app.emit(SFO_EVENT_CHANNEL, &ev);
        }
    });
    tx
}

#[tauri::command]
pub fn check_scan_warnings(
    bridge: State<'_, AppBridge>,
    roots: Vec<String>,
) -> Vec<StorageWarning> {
    bridge.check_scan_warnings(&roots)
}

#[tauri::command]
pub fn start_scan(
    app: AppHandle,
    bridge: State<'_, AppBridge>,
    req: ScanRequest,
) -> Result<(), String> {
    let sink = spawn_event_emitter(app);
    bridge.start_scan(req, sink).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pause_scan(bridge: State<'_, AppBridge>) -> Result<(), String> {
    bridge.pause_scan().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn resume_scan(bridge: State<'_, AppBridge>) -> Result<(), String> {
    bridge.resume_scan().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn cancel_scan(app: AppHandle, bridge: State<'_, AppBridge>) -> Result<(), String> {
    let sink = spawn_event_emitter(app);
    bridge.cancel_scan(Some(&sink)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn preview_organize(
    app: AppHandle,
    bridge: State<'_, AppBridge>,
    req: OrganizeRequest,
) -> Result<PreviewSliceDto, String> {
    let sink = spawn_event_emitter(app);
    bridge
        .preview_organize(&req, Some(&sink))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_organize_preview_slice(
    bridge: State<'_, AppBridge>,
    offset: usize,
    limit: usize,
) -> Result<PreviewSliceDto, String> {
    bridge
        .get_organize_preview_slice(offset, limit)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn toggle_organize_row(
    bridge: State<'_, AppBridge>,
    index: usize,
    selected: bool,
) -> Result<PreviewSliceDto, String> {
    bridge
        .toggle_organize_row(index, selected)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_all_organize_rows(
    bridge: State<'_, AppBridge>,
    selected: bool,
) -> Result<PreviewSliceDto, String> {
    bridge
        .set_all_organize_rows(selected)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_organize_confirmation(bridge: State<'_, AppBridge>) -> Result<ConfirmationInfo, String> {
    bridge
        .get_organize_confirmation()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn execute_organize(
    app: AppHandle,
    bridge: State<'_, AppBridge>,
    dry_run: bool,
    acknowledged_large_batch: bool,
) -> Result<ExecutionSummaryDto, String> {
    let sink = spawn_event_emitter(app);
    bridge
        .execute_organize(dry_run, acknowledged_large_batch, Some(&sink))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn run_dedup(
    app: AppHandle,
    bridge: State<'_, AppBridge>,
    req: DedupRequest,
) -> Result<DuplicateSliceDto, String> {
    let sink = spawn_event_emitter(app);
    bridge
        .run_dedup(&req, Some(&sink))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_duplicate_groups_slice(
    bridge: State<'_, AppBridge>,
    offset: usize,
    limit: usize,
) -> Result<DuplicateSliceDto, String> {
    bridge
        .get_duplicate_groups_slice(offset, limit)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_duplicate_master(
    bridge: State<'_, AppBridge>,
    group_index: usize,
    file_index: usize,
) -> Result<DuplicateSliceDto, String> {
    bridge
        .set_duplicate_master(group_index, file_index)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn auto_select_masters(
    bridge: State<'_, AppBridge>,
    req: DedupRequest,
) -> Result<DuplicateSliceDto, String> {
    bridge.auto_select_masters(&req).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn toggle_duplicate_trash(
    bridge: State<'_, AppBridge>,
    group_index: usize,
    file_index: usize,
    selected: bool,
) -> Result<DuplicateSliceDto, String> {
    bridge
        .toggle_duplicate_trash(group_index, file_index, selected)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_dedup_confirmation(bridge: State<'_, AppBridge>) -> Result<ConfirmationInfo, String> {
    bridge.get_dedup_confirmation().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn execute_dedup_trash(
    app: AppHandle,
    bridge: State<'_, AppBridge>,
    dry_run: bool,
    acknowledged_large_batch: bool,
) -> Result<ExecutionSummaryDto, String> {
    let sink = spawn_event_emitter(app);
    bridge
        .execute_dedup_trash(dry_run, acknowledged_large_batch, Some(&sink))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn execute_dedup_hardlink(
    app: AppHandle,
    bridge: State<'_, AppBridge>,
    dry_run: bool,
    confirmed_hardlink_warning: bool,
) -> Result<ExecutionSummaryDto, String> {
    let sink = spawn_event_emitter(app);
    bridge
        .execute_dedup_hardlink(dry_run, confirmed_hardlink_warning, Some(&sink))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn find_similar_images(
    bridge: State<'_, AppBridge>,
    max_distance: u32,
    req: DedupRequest,
) -> Result<Vec<SimilarGroupDto>, String> {
    bridge
        .find_similar_images(max_distance, &req)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn check_for_updates(app: AppHandle) -> Result<Option<String>, String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    match updater.check().await.map_err(|e| e.to_string())? {
        Some(update) => Ok(Some(update.version)),
        None => Ok(None),
    }
}

#[tauri::command]
pub fn list_history_batches(bridge: State<'_, AppBridge>) -> Result<Vec<BatchDto>, String> {
    bridge.list_history_batches().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_batch_detail(
    bridge: State<'_, AppBridge>,
    batch_id: i64,
) -> Result<Vec<OperationDto>, String> {
    bridge.get_batch_detail(batch_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn undo_batch(
    app: AppHandle,
    bridge: State<'_, AppBridge>,
    batch_id: i64,
) -> Result<UndoSummaryDto, String> {
    let sink = spawn_event_emitter(app);
    bridge
        .undo_batch(batch_id, Some(&sink))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_pending_operations(bridge: State<'_, AppBridge>) -> Result<Vec<OperationDto>, String> {
    bridge.get_pending_operations().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn clear_history(bridge: State<'_, AppBridge>) -> Result<(), String> {
    bridge.clear_history().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_system_blacklist(bridge: State<'_, AppBridge>) -> Vec<String> {
    bridge.get_system_blacklist()
}

#[tauri::command]
pub fn get_settings(bridge: State<'_, AppBridge>) -> AppSettings {
    bridge.get_settings()
}

#[tauri::command]
pub fn update_settings(bridge: State<'_, AppBridge>, settings: AppSettings) -> AppSettings {
    bridge.update_settings(settings)
}

#[tauri::command]
pub fn export_report_to_file(
    bridge: State<'_, AppBridge>,
    kind: ReportKind,
    format: ReportFormat,
    output_path: String,
) -> Result<(), String> {
    bridge
        .export_report_to_file(kind, format, &output_path)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_profile(
    bridge: State<'_, AppBridge>,
    name: String,
    req: OrganizeRequest,
) -> Result<i64, String> {
    bridge.save_profile(&name, &req).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn load_profile(
    bridge: State<'_, AppBridge>,
    name: String,
) -> Result<OrganizerProfile, String> {
    bridge.load_profile(&name).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_profiles(bridge: State<'_, AppBridge>) -> Result<Vec<ProfileSummary>, String> {
    bridge.list_profiles().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn rename_profile(
    bridge: State<'_, AppBridge>,
    old_name: String,
    new_name: String,
) -> Result<(), String> {
    bridge
        .rename_profile(&old_name, &new_name)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_profile(bridge: State<'_, AppBridge>, name: String) -> Result<bool, String> {
    bridge.delete_profile(&name).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn export_profile(bridge: State<'_, AppBridge>, name: String) -> Result<String, String> {
    bridge.export_profile(&name).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn import_profile(
    bridge: State<'_, AppBridge>,
    json_str: String,
) -> Result<OrganizerProfile, String> {
    bridge.import_profile(&json_str).map_err(|e| e.to_string())
}
