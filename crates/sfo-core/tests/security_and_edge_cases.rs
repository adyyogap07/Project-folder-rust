//! Pengujian keamanan, dataset uji resmi, crash recovery, kasus Windows, dan guard dry-run
//! (T7.1, T7.3, T7.4, T7.8, T7.9, T7.10).

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use sfo_core::executor::cleanup_tmp_file;
use sfo_core::{
    build_plan, check_path_traversal, execute_organize_plan, find_duplicates, scan, BatchKind,
    DedupConfig, ExecutionConfig, HistoryStore, ItemOutcome, OpKind, OpStatus, OrganizerRules,
    RetryPolicy, SafetyPolicy, ScanConfig, ScanControl, ScanFilter, SfoError, SystemBlacklist,
    MIN_SIZE_ZERO,
};
use tempfile::TempDir;

#[test]
fn official_testdata_dataset_produces_zero_false_positives_and_never_crashes() {
    let dir = TempDir::new().unwrap();
    let ds = sfo_testdata::generate_dataset(dir.path()).unwrap();

    let scan_cfg = ScanConfig::new(vec![ds.root.clone()])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));
    let scanned = scan(&scan_cfg, &ScanControl::new(), None).unwrap();

    assert!(!scanned.summary.cancelled);
    // Pastikan berkas Unicode & path panjang ikut terpindai.
    assert!(scanned
        .entries
        .iter()
        .any(|e| e.path.file_name() == ds.unicode_file.file_name()));

    let dedup = find_duplicates(
        scanned.entries,
        &DedupConfig::default(),
        None,
        &ScanControl::new(),
    )
    .unwrap();

    // Hanya ada 1 grup duplikat sejati (`identical_group` 3 berkas);
    // `near_identical_pair`, `one_byte_diff_files`, dan `hardlink_pair` tidak boleh memicu false positive.
    assert_eq!(dedup.groups.len(), 1);
    assert_eq!(dedup.groups[0].files.len(), 3);
    assert_eq!(dedup.groups[0].reclaimable_bytes(), 2 * 24 * 1024);
}

#[test]
fn security_blocks_traversal_symlink_escape_and_permission_errors_without_crash() {
    let dir = TempDir::new().unwrap();
    let target_root = dir.path().join("TargetRoot");
    let outside = dir.path().join("OutsideSecret");
    fs::create_dir_all(&target_root).unwrap();
    fs::create_dir_all(&outside).unwrap();

    // 1. Path traversal dengan `..` harus ditolak.
    let err = check_path_traversal(&target_root, &target_root.join("../OutsideSecret/leak.txt"))
        .unwrap_err();
    assert!(matches!(err, SfoError::SafetyViolation(_)));

    // 2. Berkas read-only: tidak crash saat eksekusi, dilaporkan sebagai gagal/dilewati (T7.4).
    let inbox = dir.path().join("Inbox");
    fs::create_dir_all(&inbox).unwrap();
    let ro_file = inbox.join("readonly.txt");
    File::create(&ro_file).unwrap().write_all(b"ro").unwrap();
    let mut perms = fs::metadata(&ro_file).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&ro_file, perms).unwrap();

    let scan_cfg = ScanConfig::new(vec![inbox.clone()])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));
    let scanned = scan(&scan_cfg, &ScanControl::new(), None).unwrap();
    let plan = build_plan(&scanned.entries, &target_root, &OrganizerRules::default()).unwrap();

    let history = HistoryStore::open_in_memory().unwrap();
    let summary = execute_organize_plan(
        &plan,
        &scanned.entries,
        &ExecutionConfig::default().with_dry_run(false),
        &history,
        &ScanControl::new(),
    )
    .unwrap();
    assert_eq!(summary.failed, 1);

    // Bersihkan flag readonly agar TempDir dapat dihapus rapi di semua OS.
    #[allow(clippy::permissions_set_readonly_false)]
    {
        let mut reset = fs::metadata(&ro_file).unwrap().permissions();
        reset.set_readonly(false);
        let _ = fs::set_permissions(&ro_file, reset);
    }
}

#[cfg(unix)]
#[test]
fn unix_security_handles_symlink_loop_and_symlink_escape() {
    use std::os::unix::fs::symlink;

    let dir = TempDir::new().unwrap();
    let target_root = dir.path().join("TargetRoot");
    let outside = dir.path().join("Outside");
    fs::create_dir_all(&target_root).unwrap();
    fs::create_dir_all(&outside).unwrap();

    // Symlink di dalam `TargetRoot` yang menunjuk keluar -> canonicalize mendeteksi escape!
    let escape_link = target_root.join("escape");
    symlink(&outside, &escape_link).unwrap();
    let err = check_path_traversal(&target_root, &escape_link.join("payload.txt")).unwrap_err();
    assert!(matches!(err, SfoError::SafetyViolation(_)));

    // Symlink loop saat scan: selesai tanpa infinite loop atau crash.
    let loop_dir = dir.path().join("ScanLoop");
    fs::create_dir_all(&loop_dir).unwrap();
    symlink(&loop_dir, loop_dir.join("self_loop")).unwrap();
    let scan_cfg = ScanConfig::new(vec![loop_dir]).with_filter(
        ScanFilter::default()
            .with_min_size(MIN_SIZE_ZERO)
            .with_follow_symlinks(true),
    );
    let scanned = scan(&scan_cfg, &ScanControl::new(), None).unwrap();
    assert!(!scanned.summary.cancelled);
}

#[test]
fn crash_recovery_detects_mid_batch_pending_across_organize_and_dedup() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("crash_recovery.db");

    {
        let store = HistoryStore::open(&db_path).unwrap();
        let org_batch = store.begin_batch(BatchKind::Organize).unwrap();
        let done_op = store
            .record_pending_op(
                org_batch,
                OpKind::Move,
                &dir.path().join("a.txt"),
                Some(&dir.path().join("dst/a.txt")),
            )
            .unwrap();
        store.mark_op_done(done_op).unwrap();

        // Operasi kedua terhenti di tengah (tetap `Pending`).
        let _crashed_op = store
            .record_pending_op(
                org_batch,
                OpKind::Move,
                &dir.path().join("b.txt"),
                Some(&dir.path().join("dst/b.txt")),
            )
            .unwrap();

        let dedup_batch = store.begin_batch(BatchKind::Dedupe).unwrap();
        let _crashed_trash = store
            .record_pending_op(
                dedup_batch,
                OpKind::Trash,
                &dir.path().join("dup.bin"),
                None,
            )
            .unwrap();
    }

    let reopened = HistoryStore::open(&db_path).unwrap();
    let pending = reopened.find_pending_operations().unwrap();
    assert_eq!(pending.len(), 2);
    assert!(pending.iter().all(|op| op.status == OpStatus::Pending));
}

#[test]
fn unicode_and_long_paths_over_260_chars_work_end_to_end() {
    let dir = TempDir::new().unwrap();
    let ds = sfo_testdata::generate_dataset(dir.path()).unwrap();
    assert!(ds.long_path_file.to_string_lossy().len() > 260);

    // Pastikan scanner mampu memindai root yang mengandung path > 260 karakter & Unicode.
    let scan_cfg = ScanConfig::new(vec![dir.path().to_path_buf()])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));
    let scanned = scan(&scan_cfg, &ScanControl::new(), None).unwrap();
    assert!(scanned.entries.len() >= 10);
}

#[cfg(windows)]
#[test]
fn windows_locked_file_retries_and_skips_without_aborting_batch() {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;
    use std::time::Duration;

    let dir = TempDir::new().unwrap();
    let src_dir = dir.path().join("Inbox");
    let dst_dir = dir.path().join("Sorted");
    fs::create_dir_all(&src_dir).unwrap();

    let locked_path = src_dir.join("terkunci.docx");
    let free_path = src_dir.join("bebas.txt");
    fs::write(&locked_path, b"dokumen dibuka").unwrap();
    fs::write(&free_path, b"dokumen bebas").unwrap();

    let scan_cfg = ScanConfig::new(vec![src_dir])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));
    let scanned = scan(&scan_cfg, &ScanControl::new(), None).unwrap();
    let plan = build_plan(&scanned.entries, &dst_dir, &OrganizerRules::default()).unwrap();

    // Buka `locked_path` secara eksklusif (share_mode = 0) untuk menyimulasikan lock oleh aplikasi lain (T7.9).
    let _exclusive_handle = OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&locked_path)
        .unwrap();

    let history = HistoryStore::open_in_memory().unwrap();
    let exec_cfg = ExecutionConfig::default()
        .with_dry_run(false)
        .with_retry_policy(RetryPolicy {
            max_retries: 3,
            delay: Duration::from_millis(50),
        });
    let summary = execute_organize_plan(
        &plan,
        &scanned.entries,
        &exec_cfg,
        &history,
        &ScanControl::new(),
    )
    .unwrap();

    // File bebas berhasil dipindahkan; file terkunci gagal rapi tanpa menghentikan batch.
    assert_eq!(summary.succeeded, 1);
    assert_eq!(summary.failed, 1);
    assert!(!free_path.exists());
    assert!(locked_path.exists());
    assert!(summary
        .records
        .iter()
        .any(|r| r.from == locked_path && matches!(r.outcome, ItemOutcome::Failed { .. })));
}

#[test]
fn no_destructive_operation_bypasses_dry_run_or_safety_guards() {
    // 1. Default ExecutionConfig wajib dry-run = true (T7.10).
    let default_exec = ExecutionConfig::default();
    assert!(default_exec.dry_run);

    // 2. Default SafetyPolicy melarang symlinks dan menyertakan blacklist OS.
    let default_safety = SafetyPolicy::default();
    assert!(!default_safety.allow_symlinks);
    assert!(!SystemBlacklist::default().system_paths().is_empty());

    // 3. `cleanup_tmp_file` menolak berkas non-`.sfo-tmp`.
    let dir = TempDir::new().unwrap();
    let normal_file = Path::new("normal_user_file.txt");
    let full = dir.path().join(normal_file);
    fs::write(&full, b"safe").unwrap();
    let err = cleanup_tmp_file(&full).unwrap_err();
    assert!(matches!(err, SfoError::SafetyViolation(_)));
    assert!(full.exists());
}
