//! Test integrasi jembatan UI ↔ core (`AppBridge` & `AppState`) untuk Epik 5.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use crossbeam_channel::unbounded;
use sfo_app::{
    AppBridge, AppSettings, AppState, ConfirmationInfo, DedupRequest, Language, OrganizeRequest,
    ReportKind, ScanRequest, ThemeMode, UiEvent, DESTRUCTIVE_ACK_THRESHOLD,
};
use sfo_core::{
    BatchKind, DateFormat, DateSource, HistoryStore, MatchMode, OpKind, ReportFormat, SfoError,
    MIN_SIZE_ZERO,
};
use tempfile::TempDir;

fn write_file(path: &Path, data: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let mut f = File::create(path).unwrap();
    f.write_all(data).unwrap();
}

#[test]
fn organizer_bridge_flow_scan_preview_toggle_execute_and_undo() {
    let dir = TempDir::new().unwrap();
    let src_dir = dir.path().join("Downloads");
    let dst_dir = dir.path().join("Sorted");

    let file_a = src_dir.join("laporan.pdf");
    let file_b = src_dir.join("foto.jpg");
    write_file(&file_a, b"pdf");
    write_file(&file_b, b"jpg");

    let history = HistoryStore::open_in_memory().unwrap();
    let bridge = AppBridge::new(Arc::new(AppState::new(history, None)));

    let (tx, rx) = unbounded::<UiEvent>();
    let count = bridge
        .run_scan_sync(
            &ScanRequest {
                roots: vec![src_dir.to_string_lossy().into_owned()],
                min_size: MIN_SIZE_ZERO,
                exclude_patterns: vec![".git".to_owned()],
                extensions: vec![],
                include_subfolders: true,
                follow_symlinks: false,
            },
            Some(&tx),
        )
        .unwrap();
    assert_eq!(count, 2);

    let slice = bridge
        .preview_organize(
            &OrganizeRequest {
                target_root: dst_dir.to_string_lossy().into_owned(),
                by_category: true,
                by_date: true,
                date_source: DateSource::Modified,
                date_format: DateFormat::YearMonth,
                custom_template: None,
                regex_rules: Vec::new(),
            },
            Some(&tx),
        )
        .unwrap();
    assert_eq!(slice.total, 2);
    assert_eq!(slice.selected_count, 2);

    // Batalkan centang satu baris -> hanya 1 file yang akan dipindahkan.
    let updated_slice = bridge.toggle_organize_row(0, false).unwrap();
    assert_eq!(updated_slice.selected_count, 1);

    // Dry-run tidak mengubah disk maupun riwayat.
    let dry = bridge.execute_organize(true, false, Some(&tx)).unwrap();
    assert!(dry.dry_run);
    assert!(file_a.exists() && file_b.exists());
    assert!(bridge.list_history_batches().unwrap().is_empty());

    // Eksekusi nyata hanya memindahkan 1 file yang dicentang.
    let exec = bridge.execute_organize(false, false, Some(&tx)).unwrap();
    assert!(!exec.dry_run);
    assert_eq!(exec.succeeded, 1);

    let batches = bridge.list_history_batches().unwrap();
    assert_eq!(batches.len(), 1);
    let ops = bridge.get_batch_detail(batches[0].id).unwrap();
    assert_eq!(ops.len(), 1);

    // Undo batch mengembalikan berkas ke posisi awal.
    let undo_res = bridge.undo_batch(batches[0].id, Some(&tx)).unwrap();
    assert_eq!(undo_res.undone, 1);
    assert!(file_a.exists() && file_b.exists());

    drop(tx);
    let events: Vec<UiEvent> = rx.iter().collect();
    assert!(events
        .iter()
        .any(|e| matches!(e, UiEvent::ScanFinished(s) if s.files_scanned == 2)));
    assert!(events
        .iter()
        .any(|e| matches!(e, UiEvent::OrganizePlanned { total_rows: 2, .. })));
    assert!(events
        .iter()
        .any(|e| matches!(e, UiEvent::ExecutionCompleted(_))));
    assert!(events
        .iter()
        .any(|e| matches!(e, UiEvent::UndoCompleted(_))));
}

#[test]
fn duplicates_bridge_marks_hardlinks_and_supports_master_selection() {
    let dir = TempDir::new().unwrap();
    let payload = vec![0x41u8; 16_384];

    let master_candidate = dir.path().join("docs/foto.jpg");
    let link_copy = dir.path().join("pics/foto_link.jpg");
    let dup_copy = dir.path().join("downloads/foto (1).jpg");

    write_file(&master_candidate, &payload);
    fs::create_dir_all(link_copy.parent().unwrap()).unwrap();
    fs::hard_link(&master_candidate, &link_copy).unwrap();
    write_file(&dup_copy, &payload);

    let history = HistoryStore::open_in_memory().unwrap();
    let bridge = AppBridge::new(Arc::new(AppState::new(history, None)));

    bridge
        .run_scan_sync(
            &ScanRequest {
                roots: vec![dir.path().to_string_lossy().into_owned()],
                min_size: MIN_SIZE_ZERO,
                exclude_patterns: vec![],
                extensions: vec![],
                include_subfolders: true,
                follow_symlinks: false,
            },
            None,
        )
        .unwrap();

    let slice = bridge
        .run_dedup(
            &DedupRequest {
                match_mode: MatchMode::ContentOnly,
                priority_folders: vec![dir.path().join("docs").to_string_lossy().into_owned()],
                ..DedupRequest::default()
            },
            None,
        )
        .unwrap();

    assert_eq!(slice.total_groups, 1);
    let group = &slice.groups[0];
    assert_eq!(group.files.len(), 3);
    assert_eq!(group.reclaimable_bytes, 16_384);
    assert_eq!(slice.selected_trash_count, 1);

    let hardlink_file = group.files.iter().find(|f| f.is_hardlink).unwrap();
    assert!(!hardlink_file.selected_for_trash);

    // Ganti master ke salinan di downloads -> salinan di docs otomatis jadi target Trash.
    let dup_idx = group
        .files
        .iter()
        .find(|f| f.path.ends_with("foto (1).jpg"))
        .unwrap()
        .file_index;
    let updated = bridge.set_duplicate_master(0, dup_idx).unwrap();
    assert!(updated.groups[0].files[dup_idx].is_master);
    assert_eq!(updated.selected_trash_count, 1);

    // Jalankan auto-select master kembali -> kembali memilih folder prioritas `docs`.
    let auto_res = bridge
        .auto_select_masters(&DedupRequest {
            match_mode: MatchMode::ContentOnly,
            priority_folders: vec![dir.path().join("docs").to_string_lossy().into_owned()],
            ..DedupRequest::default()
        })
        .unwrap();
    let new_master = auto_res.groups[0]
        .files
        .iter()
        .find(|f| f.is_master)
        .unwrap();
    assert!(new_master.path.ends_with("foto.jpg"));
}

#[test]
fn large_batch_confirmation_guard_enforces_500_file_threshold() {
    let dir = TempDir::new().unwrap();
    let src_dir = dir.path().join("Many");
    let dst_dir = dir.path().join("Out");

    let count = DESTRUCTIVE_ACK_THRESHOLD + 5; // 505 file
    for i in 0..count {
        write_file(&src_dir.join(format!("item_{i:04}.txt")), b"x");
    }

    let history = HistoryStore::open_in_memory().unwrap();
    let bridge = AppBridge::new(Arc::new(AppState::new(history, None)));

    bridge
        .run_scan_sync(
            &ScanRequest {
                roots: vec![src_dir.to_string_lossy().into_owned()],
                min_size: MIN_SIZE_ZERO,
                exclude_patterns: vec![],
                extensions: vec![],
                include_subfolders: true,
                follow_symlinks: false,
            },
            None,
        )
        .unwrap();

    let preview = bridge
        .preview_organize(
            &OrganizeRequest {
                target_root: dst_dir.to_string_lossy().into_owned(),
                by_category: true,
                by_date: false,
                date_source: DateSource::Modified,
                date_format: DateFormat::YearMonth,
                custom_template: None,
                regex_rules: Vec::new(),
            },
            None,
        )
        .unwrap();
    assert_eq!(preview.total, count);

    // Uji pagination / virtual slice di tengah & akhir daftar.
    let tail_slice = bridge.get_organize_preview_slice(500, 20).unwrap();
    assert_eq!(tail_slice.offset, 500);
    assert_eq!(tail_slice.rows.len(), 5);

    let confirm_info = bridge.get_organize_confirmation().unwrap();
    assert!(confirm_info.requires_ack);
    assert!(!ConfirmationInfo::is_confirmed(
        confirm_info.file_count,
        false
    ));
    assert!(ConfirmationInfo::is_confirmed(
        confirm_info.file_count,
        true
    ));

    // Tanpa `acknowledged = true`, eksekusi harus ditolak oleh SafetyViolation!
    let err = bridge.execute_organize(false, false, None).unwrap_err();
    assert!(matches!(err, SfoError::SafetyViolation(_)));

    // Dengan `acknowledged = true`, eksekusi berjalan sukses.
    let ok = bridge.execute_organize(false, true, None).unwrap();
    assert_eq!(ok.succeeded, count);
}

#[test]
fn settings_blacklist_pending_recovery_and_clear_history_work() {
    let history = HistoryStore::open_in_memory().unwrap();
    let batch_id = history.begin_batch(BatchKind::Organize).unwrap();
    let _ = history
        .record_pending_op(
            batch_id,
            OpKind::Move,
            Path::new("a.txt"),
            Some(Path::new("b.txt")),
        )
        .unwrap();

    let bridge = AppBridge::new(Arc::new(AppState::new(history, None)));

    // Pending terdeteksi untuk banner crash recovery (T5.20).
    let pending = bridge.get_pending_operations().unwrap();
    assert_eq!(pending.len(), 1);

    // Blacklist read-only selalu terisi (T5.24).
    assert!(!bridge.get_system_blacklist().is_empty());

    // Tema dan bahasa dapat diubah (T5.22, T5.23).
    let updated = bridge.update_settings(AppSettings {
        theme: ThemeMode::Dark,
        language: Language::En,
        ..AppSettings::default()
    });
    assert_eq!(updated.theme, ThemeMode::Dark);
    assert_eq!(updated.language, Language::En);
    assert_eq!(bridge.get_settings().theme, ThemeMode::Dark);

    // Hapus riwayat membersihkan batch & pending operations (T5.25).
    bridge.clear_history().unwrap();
    assert!(bridge.list_history_batches().unwrap().is_empty());
    assert!(bridge.get_pending_operations().unwrap().is_empty());
}

#[test]
fn bridge_profiles_and_report_export_roundtrip() {
    let dir = TempDir::new().unwrap();
    let src_dir = dir.path().join("Inbox");
    write_file(&src_dir.join("notes.txt"), b"hello");

    let history = HistoryStore::open_in_memory().unwrap();
    let bridge = AppBridge::new(Arc::new(AppState::new(history, None)));

    let org_req = OrganizeRequest {
        target_root: dir.path().join("Out").to_string_lossy().into_owned(),
        by_category: true,
        by_date: true,
        date_source: DateSource::Modified,
        date_format: DateFormat::YearMonth,
        custom_template: Some("{category}/{year}/{name}".to_owned()),
        regex_rules: Vec::new(),
    };

    bridge.save_profile("Kerja", &org_req).unwrap();
    assert_eq!(bridge.list_profiles().unwrap().len(), 1);
    let json = bridge.export_profile("Kerja").unwrap();
    bridge.rename_profile("Kerja", "Kerja Lama").unwrap();
    let imported = bridge.import_profile(&json).unwrap();
    assert_eq!(imported.name, "Kerja");
    assert!(bridge.delete_profile("Kerja Lama").unwrap());

    bridge
        .run_scan_sync(
            &ScanRequest {
                roots: vec![src_dir.to_string_lossy().into_owned()],
                min_size: MIN_SIZE_ZERO,
                exclude_patterns: vec![],
                extensions: vec![],
                include_subfolders: true,
                follow_symlinks: false,
            },
            None,
        )
        .unwrap();
    bridge.preview_organize(&org_req, None).unwrap();

    let csv = bridge
        .export_report(ReportKind::Organize, ReportFormat::Csv)
        .unwrap();
    assert!(csv.contains("notes.txt"));
    let scan_json = bridge
        .export_report(ReportKind::Scan, ReportFormat::Json)
        .unwrap();
    assert!(scan_json.contains("notes.txt"));
}

#[test]
fn bridge_hardlink_replacement_requires_separate_warning_confirmation() {
    let dir = TempDir::new().unwrap();
    let payload = vec![0x33u8; 8_192];
    write_file(&dir.path().join("docs/orig.bin"), &payload);
    write_file(&dir.path().join("dl/copy.bin"), &payload);

    let history = HistoryStore::open_in_memory().unwrap();
    let bridge = AppBridge::new(Arc::new(AppState::new(history, None)));

    bridge
        .run_scan_sync(
            &ScanRequest {
                roots: vec![dir.path().to_string_lossy().into_owned()],
                min_size: MIN_SIZE_ZERO,
                exclude_patterns: vec![],
                extensions: vec![],
                include_subfolders: true,
                follow_symlinks: false,
            },
            None,
        )
        .unwrap();

    bridge
        .run_dedup(
            &DedupRequest {
                priority_folders: vec![dir.path().join("docs").to_string_lossy().into_owned()],
                ..DedupRequest::default()
            },
            None,
        )
        .unwrap();

    let err = bridge
        .execute_dedup_hardlink(false, false, None)
        .unwrap_err();
    assert!(matches!(err, SfoError::SafetyViolation(_)));

    let ok = bridge.execute_dedup_hardlink(false, true, None).unwrap();
    assert_eq!(ok.succeeded, 1);
}
