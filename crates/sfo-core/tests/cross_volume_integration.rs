//! Test integrasi lintas volume (T7.2).
//!
//! Di CI Linux (`.github/workflows/ci.yml`), dua mount `tmpfs` terpisah dipasang
//! dan disetel melalui `SFO_CROSS_VOLUME_DIR_A` dan `SFO_CROSS_VOLUME_DIR_B`
//! sehingga `fs::rename` memicu `EXDEV` kernel nyata dan melatih jalur
//! `copy_verify_replace`, pelestarian atribut, pembersihan `.sfo-tmp`, serta undo.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use sfo_core::executor::SFO_TMP_SUFFIX;
use sfo_core::{
    build_plan, execute_organize_plan, scan, undo_batch, ExecutionConfig, HistoryStore,
    OrganizerRules, RetryPolicy, SafetyPolicy, ScanConfig, ScanControl, ScanFilter, MIN_SIZE_ZERO,
};
use tempfile::TempDir;

#[test]
fn cross_volume_move_and_undo_preserve_integrity_without_tmp_residue() {
    let (dir_a, dir_b) = match (
        std::env::var_os("SFO_CROSS_VOLUME_DIR_A"),
        std::env::var_os("SFO_CROSS_VOLUME_DIR_B"),
    ) {
        (Some(a), Some(b)) => (
            TempDir::new_in(PathBuf::from(a)).unwrap(),
            TempDir::new_in(PathBuf::from(b)).unwrap(),
        ),
        _ => {
            // Fallback lokal jika tidak berada di lingkungan dengan 2 mount terpisah.
            (TempDir::new().unwrap(), TempDir::new().unwrap())
        }
    };

    let src_root = dir_a.path().join("src");
    let dst_root = dir_b.path().join("dst");
    fs::create_dir_all(&src_root).unwrap();
    fs::create_dir_all(&dst_root).unwrap();

    let src_file = src_root.join("video_besar.mp4");
    let payload = vec![0x6Cu8; 128 * 1024];
    fs::write(&src_file, &payload).unwrap();

    let target_mtime = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    fs::OpenOptions::new()
        .write(true)
        .open(&src_file)
        .unwrap()
        .set_modified(target_mtime)
        .unwrap();

    let scan_cfg = ScanConfig::new(vec![src_root.clone()])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));
    let scanned = scan(&scan_cfg, &ScanControl::new(), None).unwrap();
    let plan = build_plan(&scanned.entries, &dst_root, &OrganizerRules::default()).unwrap();
    let expected_dst = plan.plans[0].to.clone();

    let history = HistoryStore::open_in_memory().unwrap();
    let summary = execute_organize_plan(
        &plan,
        &scanned.entries,
        &ExecutionConfig::default().with_dry_run(false),
        &history,
        &ScanControl::new(),
    )
    .unwrap();

    assert_eq!(summary.succeeded, 1);
    assert!(!src_file.exists());
    assert_eq!(fs::read(&expected_dst).unwrap(), payload);
    assert_eq!(
        fs::metadata(&expected_dst).unwrap().modified().unwrap(),
        target_mtime
    );

    // Pastikan tidak ada file .sfo-tmp tertinggal di volume sumber maupun tujuan.
    for dir in [&src_root, expected_dst.parent().unwrap()] {
        for entry in fs::read_dir(dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !name.ends_with(SFO_TMP_SUFFIX),
                "residu tmp tertinggal: {name}"
            );
        }
    }

    // Undo kembali melintasi batas volume.
    let batch_id = summary.batch_id.unwrap();
    let undo_res = undo_batch(
        &history,
        batch_id,
        &SafetyPolicy::default(),
        &RetryPolicy::default(),
    )
    .unwrap();
    assert_eq!(undo_res.undone, 1);
    assert_eq!(fs::read(&src_file).unwrap(), payload);
    assert!(!expected_dst.exists());
}
