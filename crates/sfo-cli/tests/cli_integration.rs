//! Test integrasi CLI `sfo` dengan folder sementara `tempfile` (T10.1–T10.5).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::process::Command;

use sfo_cli::{EXIT_INVALID_INPUT, EXIT_OK, EXIT_SAFETY_OR_CONFIRMATION};
use tempfile::TempDir;

fn sfo_bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_sfo"))
}

fn write_file(path: &Path, data: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let mut f = File::create(path).unwrap();
    f.write_all(data).unwrap();
}

#[test]
fn cli_scan_and_dedupe_output_valid_json_and_csv() {
    let dir = TempDir::new().unwrap();
    let src = dir.path().join("Data");
    let db = dir.path().join("Db");
    let payload = vec![0x4Au8; 8_192];
    write_file(&src.join("a.bin"), &payload);
    write_file(&src.join("b.bin"), &payload);

    // 1. `sfo scan --format json`
    let scan_out = sfo_bin()
        .args([
            "--db-dir",
            db.to_str().unwrap(),
            "--format",
            "json",
            "scan",
            src.to_str().unwrap(),
            "--min-size",
            "0",
        ])
        .output()
        .unwrap();
    assert_eq!(scan_out.status.code(), Some(i32::from(EXIT_OK)));
    let parsed: serde_json::Value = serde_json::from_slice(&scan_out.stdout).unwrap();
    assert_eq!(parsed["files"].as_array().unwrap().len(), 2);

    // 2. `sfo scan --dedupe --format csv`
    let dedupe_out = sfo_bin()
        .args([
            "--db-dir",
            db.to_str().unwrap(),
            "--format",
            "csv",
            "scan",
            src.to_str().unwrap(),
            "--min-size",
            "0",
            "--dedupe",
        ])
        .output()
        .unwrap();
    assert_eq!(dedupe_out.status.code(), Some(i32::from(EXIT_OK)));
    let csv = String::from_utf8_lossy(&dedupe_out.stdout);
    assert!(csv.contains("master"));
    assert!(csv.contains("duplicate"));
}

#[test]
fn cli_organize_defaults_to_dry_run_then_executes_histories_and_undoes() {
    let dir = TempDir::new().unwrap();
    let src = dir.path().join("Inbox");
    let dst = dir.path().join("Sorted");
    let db = dir.path().join("Db");
    let doc = src.join("laporan.pdf");
    write_file(&doc, b"isi pdf");

    // 1. Default tanpa `--execute`: wajib dry-run (berkas tetap di Inbox, riwayat kosong).
    let dry_out = sfo_bin()
        .args([
            "--db-dir",
            db.to_str().unwrap(),
            "--format",
            "json",
            "organize",
            src.to_str().unwrap(),
            "--target",
            dst.to_str().unwrap(),
            "--min-size",
            "0",
        ])
        .output()
        .unwrap();
    assert_eq!(dry_out.status.code(), Some(i32::from(EXIT_OK)));
    assert!(doc.exists());
    assert!(!dst.exists());

    // 2. Dengan `--execute`: berkas dipindahkan dan batch tercatat di riwayat.
    let exec_out = sfo_bin()
        .args([
            "--db-dir",
            db.to_str().unwrap(),
            "--format",
            "json",
            "organize",
            src.to_str().unwrap(),
            "--target",
            dst.to_str().unwrap(),
            "--min-size",
            "0",
            "--execute",
        ])
        .output()
        .unwrap();
    assert_eq!(exec_out.status.code(), Some(i32::from(EXIT_OK)));
    let exec_json: serde_json::Value = serde_json::from_slice(&exec_out.stdout).unwrap();
    assert_eq!(exec_json["succeeded"], 1);
    let batch_id = exec_json["batch_id"].as_i64().unwrap();
    assert!(!doc.exists());

    // 3. `sfo history --format json` menampilkan batch tersebut.
    let hist_out = sfo_bin()
        .args([
            "--db-dir",
            db.to_str().unwrap(),
            "--format",
            "json",
            "history",
        ])
        .output()
        .unwrap();
    assert_eq!(hist_out.status.code(), Some(i32::from(EXIT_OK)));
    let batches: serde_json::Value = serde_json::from_slice(&hist_out.stdout).unwrap();
    assert_eq!(batches.as_array().unwrap().len(), 1);

    // 4. `sfo undo <id>` tanpa `--execute` bersifat dry-run (berkas belum kembali).
    let undo_dry = sfo_bin()
        .args([
            "--db-dir",
            db.to_str().unwrap(),
            "undo",
            &batch_id.to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(undo_dry.status.code(), Some(i32::from(EXIT_OK)));
    assert!(!doc.exists());

    // 5. `sfo undo <id> --execute` mengembalikan berkas.
    let undo_exec = sfo_bin()
        .args([
            "--db-dir",
            db.to_str().unwrap(),
            "undo",
            &batch_id.to_string(),
            "--execute",
        ])
        .output()
        .unwrap();
    assert_eq!(undo_exec.status.code(), Some(i32::from(EXIT_OK)));
    assert!(doc.exists());
}

#[test]
fn cli_returns_consistent_exit_codes_for_invalid_input_and_large_batch_safety() {
    let dir = TempDir::new().unwrap();
    let src = dir.path().join("Bulk");
    let dst = dir.path().join("Out");
    let db = dir.path().join("Db");

    for i in 0..505 {
        write_file(&src.join(format!("f_{i:04}.txt")), b"1");
    }

    // 1. `--execute` pada `dedupe` tanpa `--trash` -> exit code 4 (EXIT_INVALID_INPUT).
    let invalid = sfo_bin()
        .args([
            "--db-dir",
            db.to_str().unwrap(),
            "dedupe",
            src.to_str().unwrap(),
            "--execute",
        ])
        .output()
        .unwrap();
    assert_eq!(invalid.status.code(), Some(i32::from(EXIT_INVALID_INPUT)));

    // 2. `organize --execute` untuk > 500 berkas tanpa `--ack-large` -> exit code 3 (EXIT_SAFETY_OR_CONFIRMATION).
    let blocked = sfo_bin()
        .args([
            "--db-dir",
            db.to_str().unwrap(),
            "organize",
            src.to_str().unwrap(),
            "--target",
            dst.to_str().unwrap(),
            "--min-size",
            "0",
            "--execute",
        ])
        .output()
        .unwrap();
    assert_eq!(
        blocked.status.code(),
        Some(i32::from(EXIT_SAFETY_OR_CONFIRMATION))
    );
    assert!(!dst.exists());
}

#[test]
fn cli_schedule_dry_run_and_watch_require_profile_approval() {
    let dir = TempDir::new().unwrap();
    let watch_dir = dir.path().join("Inbox");
    let dst = dir.path().join("Sorted");
    let db = dir.path().join("Db");
    fs::create_dir_all(&watch_dir).unwrap();

    // 1. `sfo schedule install` tanpa `--execute` mencetak dry-run dan keluar 0.
    let sched = sfo_bin()
        .args([
            "--db-dir",
            db.to_str().unwrap(),
            "schedule",
            "install",
            "--name",
            "nightly",
            "--roots",
            watch_dir.to_str().unwrap(),
            "--cadence",
            "daily",
            "--time",
            "23:30",
        ])
        .output()
        .unwrap();
    assert_eq!(sched.status.code(), Some(i32::from(EXIT_OK)));
    assert!(String::from_utf8_lossy(&sched.stdout).contains("dry-run"));

    // 2. `sfo watch` tanpa `--approve-profile` wajib ditolak (exit code 3).
    let watch_blocked = sfo_bin()
        .args([
            "--db-dir",
            db.to_str().unwrap(),
            "watch",
            watch_dir.to_str().unwrap(),
            "--target",
            dst.to_str().unwrap(),
            "--profile",
            "Default",
        ])
        .output()
        .unwrap();
    assert_eq!(
        watch_blocked.status.code(),
        Some(i32::from(EXIT_SAFETY_OR_CONFIRMATION))
    );
}
