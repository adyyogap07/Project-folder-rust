//! Test integrasi untuk Safety (4A), Executor (4B), dan History/Undo (4C).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, SystemTime};

use sfo_core::executor::copy_verify_replace;
use sfo_core::{
    build_plan, check_path_traversal, execute_organize_plan, scan, undo_batch, BatchKind,
    ExecutionConfig, HistoryStore, ItemOutcome, OpKind, OpStatus, OrganizerRules, RetryPolicy,
    SafetyPolicy, ScanConfig, ScanControl, ScanFilter, SfoError, MIN_SIZE_ZERO,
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
fn path_traversal_outside_target_root_is_blocked() {
    let dir = TempDir::new().unwrap();
    let target_root = dir.path().join("Sorted");
    fs::create_dir_all(&target_root).unwrap();

    let escaped = target_root.join("../outside/secret.txt");
    let err = check_path_traversal(&target_root, &escaped).unwrap_err();
    assert!(matches!(err, SfoError::SafetyViolation(_)));

    let inside = target_root.join("Dokumen/2026/12/ok.pdf");
    assert!(check_path_traversal(&target_root, &inside).is_ok());
}

#[test]
fn execute_dry_run_validates_without_modifying_files_or_history() {
    let dir = TempDir::new().unwrap();
    let src_dir = dir.path().join("Inbox");
    let dst_dir = dir.path().join("Sorted");
    let src_file = src_dir.join("catatan.txt");
    write_file(&src_file, b"isi catatan");

    let scan_cfg = ScanConfig::new(vec![src_dir.clone()])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));
    let scanned = scan(&scan_cfg, &ScanControl::new(), None).unwrap();
    let plan = build_plan(&scanned.entries, &dst_dir, &OrganizerRules::default()).unwrap();

    let history = HistoryStore::open_in_memory().unwrap();
    let summary = execute_organize_plan(
        &plan,
        &scanned.entries,
        &ExecutionConfig::default(), // dry_run = true
        &history,
        &ScanControl::new(),
    )
    .unwrap();

    assert!(summary.dry_run);
    assert!(summary.batch_id.is_none());
    assert_eq!(summary.records.len(), 1);
    assert_eq!(summary.records[0].outcome, ItemOutcome::DryRunPlanned);
    assert!(src_file.exists());
    assert!(!dst_dir.exists());
    assert!(history.list_batches().unwrap().is_empty());
}

#[test]
fn execute_best_effort_skips_modified_file_as_needs_rescan_and_moves_others() {
    let dir = TempDir::new().unwrap();
    let src_dir = dir.path().join("Inbox");
    let dst_dir = dir.path().join("Sorted");

    let stable_file = src_dir.join("stabil.txt");
    let changed_file = src_dir.join("berubah.txt");
    write_file(&stable_file, b"tetap");
    write_file(&changed_file, b"awal");

    let scan_cfg = ScanConfig::new(vec![src_dir])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));
    let scanned = scan(&scan_cfg, &ScanControl::new(), None).unwrap();
    let plan = build_plan(&scanned.entries, &dst_dir, &OrganizerRules::default()).unwrap();

    // Ubah ukuran `changed_file` setelah scan sebelum eksekusi -> harus ditandai NeedsRescan (T4.6).
    write_file(&changed_file, b"isi berubah setelah scan");

    let history = HistoryStore::open_in_memory().unwrap();
    let exec_cfg = ExecutionConfig::default().with_dry_run(false);
    let summary = execute_organize_plan(
        &plan,
        &scanned.entries,
        &exec_cfg,
        &history,
        &ScanControl::new(),
    )
    .unwrap();

    assert_eq!(summary.succeeded, 1);
    assert_eq!(summary.needs_rescan, 1);
    assert_eq!(summary.failed, 0);
    assert!(!stable_file.exists());
    assert!(changed_file.exists());

    // Pastikan hanya 1 operasi Done yang tercatat di batch.
    let batch_id = summary.batch_id.unwrap();
    let ops = history.get_batch_operations(batch_id).unwrap();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].status, OpStatus::Done);
}

#[test]
fn execute_and_undo_batch_restores_files_and_guards_conflicts() {
    let dir = TempDir::new().unwrap();
    let src_dir = dir.path().join("Inbox");
    let dst_dir = dir.path().join("Sorted");

    let file_a = src_dir.join("a.pdf");
    let file_b = src_dir.join("b.jpg");
    write_file(&file_a, b"pdf bytes");
    write_file(&file_b, b"jpg bytes");

    let scan_cfg = ScanConfig::new(vec![src_dir])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));
    let scanned = scan(&scan_cfg, &ScanControl::new(), None).unwrap();
    let plan = build_plan(&scanned.entries, &dst_dir, &OrganizerRules::default()).unwrap();

    let db_path = dir.path().join("history.db");
    let history = HistoryStore::open(&db_path).unwrap();
    let exec_cfg = ExecutionConfig::default().with_dry_run(false);
    let summary = execute_organize_plan(
        &plan,
        &scanned.entries,
        &exec_cfg,
        &history,
        &ScanControl::new(),
    )
    .unwrap();

    assert_eq!(summary.succeeded, 2);
    assert!(!file_a.exists());
    assert!(!file_b.exists());

    // Buat konflik di lokasi asal `file_a` sebelum undo (T4.24).
    write_file(&file_a, b"berkas baru di tempat lama");

    let batch_id = summary.batch_id.unwrap();
    let undo_res = undo_batch(
        &history,
        batch_id,
        &SafetyPolicy::default(),
        &RetryPolicy::default(),
    )
    .unwrap();

    assert_eq!(undo_res.undone, 1); // `file_b` berhasil kembali
    assert_eq!(undo_res.failed, 1); // `file_a` gagal undo karena konflik, tidak menimpa!
    assert!(file_b.exists());
    assert_eq!(fs::read(&file_a).unwrap(), b"berkas baru di tempat lama");

    let ops = history.get_batch_operations(batch_id).unwrap();
    let op_b = ops.iter().find(|o| o.from == file_b).unwrap();
    let op_a = ops.iter().find(|o| o.from == file_a).unwrap();
    assert_eq!(op_b.status, OpStatus::Undone);
    assert_eq!(op_a.status, OpStatus::Done);
}

#[test]
fn crash_recovery_detects_pending_operations_on_reopen_and_clear_history_cleans_db() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("sfo_history.db");

    {
        let store = HistoryStore::open(&db_path).unwrap();
        let batch_id = store.begin_batch(BatchKind::Organize).unwrap();
        let _op_id = store
            .record_pending_op(
                batch_id,
                OpKind::Move,
                &dir.path().join("sedang_jalan.bin"),
                Some(&dir.path().join("tujuan/sedang_jalan.bin")),
            )
            .unwrap();
        // Simulasi aplikasi crash sebelum `mark_op_done` dipanggil.
    }

    let reopened = HistoryStore::open(&db_path).unwrap();
    let pending = reopened.find_pending_operations().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].status, OpStatus::Pending);

    reopened.clear_history().unwrap();
    assert!(reopened.find_pending_operations().unwrap().is_empty());
    assert!(reopened.list_batches().unwrap().is_empty());
}

#[test]
fn copy_verify_replace_preserves_mtime_and_never_overwrites_existing_dst() {
    let dir = TempDir::new().unwrap();
    let src = dir.path().join("src.bin");
    let dst = dir.path().join("dst.bin");
    let existing = dir.path().join("existing.bin");

    write_file(&src, b"payload blake3 terverifikasi");
    write_file(&existing, b"jangan ditimpa");

    let past = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    fs::OpenOptions::new()
        .write(true)
        .open(&src)
        .unwrap()
        .set_modified(past)
        .unwrap();

    // Tolak jika tujuan sudah ada.
    let err = copy_verify_replace(&src, &existing, &RetryPolicy::default()).unwrap_err();
    assert!(matches!(err, SfoError::SafetyViolation(_)));
    assert!(src.exists());
    assert_eq!(fs::read(&existing).unwrap(), b"jangan ditimpa");

    // Copy-verify-replace sukses dan mempertahankan mtime.
    copy_verify_replace(&src, &dst, &RetryPolicy::default()).unwrap();
    assert!(!src.exists());
    assert_eq!(fs::read(&dst).unwrap(), b"payload blake3 terverifikasi");
    let dst_mtime = fs::metadata(&dst).unwrap().modified().unwrap();
    assert_eq!(dst_mtime, past);
}

#[cfg(unix)]
#[test]
fn history_preserves_non_utf8_paths_as_sqlite_blob() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("blob_test.db");
    let store = HistoryStore::open(&db_path).unwrap();

    let raw_src = dir.path().join(OsString::from_vec(vec![
        b'f', b'o', 0xFF, 0xFE, b'.', b'd', b'a', b't',
    ]));
    let raw_dst = dir.path().join(OsString::from_vec(vec![
        b'd', b's', 0x80, 0x81, b'.', b'd', b'a', b't',
    ]));

    let batch_id = store.begin_batch(BatchKind::Organize).unwrap();
    let op_id = store
        .record_pending_op(batch_id, OpKind::Move, &raw_src, Some(&raw_dst))
        .unwrap();
    store.mark_op_done(op_id).unwrap();

    let ops = store.get_batch_operations(batch_id).unwrap();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].from, raw_src);
    assert_eq!(ops[0].to.as_ref(), Some(&raw_dst));
}
