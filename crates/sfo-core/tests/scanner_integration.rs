//! Test integrasi untuk modul `scanner` menggunakan `tempfile` (T1.9).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use crossbeam_channel::unbounded;
use sfo_core::{
    scan, FileKind, ScanConfig, ScanControl, ScanEvent, ScanFilter, DEFAULT_MIN_SIZE_BYTES,
    MIN_SIZE_1_KB, MIN_SIZE_ZERO,
};
use tempfile::TempDir;

fn write_sized_file(path: &Path, size: usize) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let mut file = File::create(path).unwrap();
    let chunk = vec![b'A'; size];
    file.write_all(&chunk).unwrap();
}

#[test]
fn default_min_size_skips_small_files_and_keeps_1mb_plus() {
    let dir = TempDir::new().unwrap();
    write_sized_file(&dir.path().join("small.txt"), 512);
    write_sized_file(
        &dir.path().join("exact_1mb.bin"),
        DEFAULT_MIN_SIZE_BYTES as usize,
    );
    write_sized_file(
        &dir.path().join("large.pdf"),
        (DEFAULT_MIN_SIZE_BYTES + 128) as usize,
    );

    let config = ScanConfig::new(vec![dir.path().to_path_buf()]);
    let control = ScanControl::new();
    let result = scan(&config, &control, None).unwrap();

    assert_eq!(result.entries.len(), 2);
    assert_eq!(result.summary.files_scanned, 2);
    assert!(!result.summary.cancelled);
    assert!(result
        .entries
        .iter()
        .any(|e| e.kind == FileKind::Dokumen && e.path.ends_with("large.pdf")));
}

#[test]
fn min_size_can_be_lowered_to_1kb_or_zero() {
    let dir = TempDir::new().unwrap();
    write_sized_file(&dir.path().join("empty.txt"), 0);
    write_sized_file(&dir.path().join("tiny.txt"), 100);
    write_sized_file(&dir.path().join("one_kb.txt"), 1_024);

    let cfg_1kb = ScanConfig::new(vec![dir.path().to_path_buf()])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_1_KB));
    let res_1kb = scan(&cfg_1kb, &ScanControl::new(), None).unwrap();
    assert_eq!(res_1kb.entries.len(), 1);

    let cfg_zero = ScanConfig::new(vec![dir.path().to_path_buf()])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));
    let res_zero = scan(&cfg_zero, &ScanControl::new(), None).unwrap();
    assert_eq!(res_zero.entries.len(), 3);
}

#[test]
fn exclude_patterns_and_extension_filter_work_together() {
    let dir = TempDir::new().unwrap();
    write_sized_file(&dir.path().join("keep.jpg"), 2_048);
    write_sized_file(&dir.path().join("nested/keep2.PNG"), 2_048);
    write_sized_file(&dir.path().join("ignore_me.txt"), 2_048);
    write_sized_file(&dir.path().join("node_modules/pkg/skip.jpg"), 2_048);
    write_sized_file(&dir.path().join(".git/objects/skip.png"), 2_048);

    let filter = ScanFilter::default()
        .with_min_size(MIN_SIZE_ZERO)
        .with_extensions(["jpg", ".png"])
        .with_exclude_patterns(["node_modules", ".git"]);
    let config = ScanConfig::new(vec![dir.path().to_path_buf()]).with_filter(filter);

    let result = scan(&config, &ScanControl::new(), None).unwrap();
    assert_eq!(result.entries.len(), 2);
    assert!(result.entries.iter().all(|e| e.kind == FileKind::Gambar));
}

#[test]
fn progress_events_are_emitted_over_crossbeam_channel() {
    let dir = TempDir::new().unwrap();
    for i in 0..10 {
        write_sized_file(&dir.path().join(format!("file_{i}.dat")), 1_024);
    }

    let (tx, rx) = unbounded();
    let config = ScanConfig::new(vec![dir.path().to_path_buf()])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO))
        .with_progress_batch_size(3);

    let result = scan(&config, &ScanControl::new(), Some(&tx)).unwrap();
    drop(tx);

    let events: Vec<ScanEvent> = rx.iter().collect();
    assert_eq!(result.summary.files_scanned, 10);
    assert!(events
        .iter()
        .any(|ev| matches!(ev, ScanEvent::Progress(p) if p.finished && p.files_scanned == 10)));
    assert!(events
        .iter()
        .any(|ev| matches!(ev, ScanEvent::Finished(s) if s.files_scanned == 10 && !s.cancelled)));
}

#[test]
fn cancel_stops_scan_gracefully_and_marks_summary_cancelled() {
    let dir = TempDir::new().unwrap();
    for i in 0..5 {
        write_sized_file(&dir.path().join(format!("f_{i}.txt")), 512);
    }

    let control = ScanControl::new();
    control.cancel();

    let config = ScanConfig::new(vec![dir.path().to_path_buf()])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));
    let result = scan(&config, &control, None).unwrap();

    assert!(result.summary.cancelled);
    assert_eq!(result.entries.len(), 0);
}

#[test]
fn hardlinks_share_same_file_id_while_distinct_files_differ() {
    let dir = TempDir::new().unwrap();
    let original = dir.path().join("original.bin");
    let hardlink = dir.path().join("hardlink.bin");
    let distinct = dir.path().join("distinct.bin");

    write_sized_file(&original, 2_048);
    fs::hard_link(&original, &hardlink).unwrap();
    write_sized_file(&distinct, 2_048);

    let config = ScanConfig::new(vec![dir.path().to_path_buf()])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));
    let result = scan(&config, &ScanControl::new(), None).unwrap();

    assert_eq!(result.entries.len(), 3);
    let orig_id = result
        .entries
        .iter()
        .find(|e| e.path == original)
        .unwrap()
        .file_id;
    let link_id = result
        .entries
        .iter()
        .find(|e| e.path == hardlink)
        .unwrap()
        .file_id;
    let dist_id = result
        .entries
        .iter()
        .find(|e| e.path == distinct)
        .unwrap()
        .file_id;

    assert_eq!(orig_id, link_id);
    assert_ne!(orig_id, dist_id);
}

#[test]
fn missing_root_is_recorded_as_error_without_crashing() {
    let dir = TempDir::new().unwrap();
    let missing = dir.path().join("does_not_exist");
    let config = ScanConfig::new(vec![missing])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));

    let result = scan(&config, &ScanControl::new(), None).unwrap();
    assert_eq!(result.entries.len(), 0);
    assert_eq!(result.summary.skipped_errors, 1);
    assert_eq!(result.errors.len(), 1);
}

#[cfg(unix)]
#[test]
fn unix_handles_non_utf8_filename_and_symlinks_without_crash() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::fs::symlink;

    let dir = TempDir::new().unwrap();

    // Nama berkas non-UTF-8 (T1.4).
    let raw_name = OsString::from_vec(vec![b'b', b'a', b'd', 0xFF, 0xFE, b'.', b't', b'x', b't']);
    let non_utf8_path = dir.path().join(raw_name);
    write_sized_file(&non_utf8_path, 512);

    // Symlink ke berkas dan symlink loop (T1.3).
    let link_file = dir.path().join("link_to_file.txt");
    symlink(&non_utf8_path, &link_file).unwrap();
    let loop_dir = dir.path().join("loop_dir");
    symlink(dir.path(), &loop_dir).unwrap();

    // Default: symlink tidak diikuti -> hanya 1 berkas asli.
    let cfg_default = ScanConfig::new(vec![dir.path().to_path_buf()])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));
    let res_default = scan(&cfg_default, &ScanControl::new(), None).unwrap();
    assert_eq!(res_default.entries.len(), 1);
    assert_eq!(res_default.entries[0].path, non_utf8_path);

    // Dengan follow_symlinks = true: tidak crash walau ada symlink loop.
    let cfg_follow = ScanConfig::new(vec![dir.path().to_path_buf()]).with_filter(
        ScanFilter::default()
            .with_min_size(MIN_SIZE_ZERO)
            .with_follow_symlinks(true),
    );
    let res_follow = scan(&cfg_follow, &ScanControl::new(), None).unwrap();
    assert!(res_follow.entries.len() >= 1);
}
