//! Verifikasi bahwa alur inti `sfo-core` berjalan 100% lokal tanpa komunikasi jaringan (T8.2).

use std::fs;
use std::path::Path;

use sfo_core::{
    build_plan, execute_organize_plan, find_duplicates, scan, undo_batch, DedupConfig,
    ExecutionConfig, HistoryStore, OrganizerRules, RetryPolicy, SafetyPolicy, ScanConfig,
    ScanControl, ScanFilter, MIN_SIZE_ZERO,
};
use tempfile::TempDir;

#[test]
fn core_source_has_no_network_dependencies_or_std_net_usage() {
    let manifest = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
    for forbidden_crate in ["reqwest", "hyper", "ureq", "surf", "isahc", "curl"] {
        assert!(
            !manifest.contains(forbidden_crate),
            "crate jaringan '{forbidden_crate}' tidak boleh ada di sfo-core"
        );
    }

    let src_dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
    let mut stack = vec![src_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                let text = fs::read_to_string(&path).unwrap();
                assert!(
                    !text.contains("std::net::")
                        && !text.contains("TcpStream")
                        && !text.contains("UdpSocket"),
                    "ditemukan penggunaan std::net di {:?}",
                    path
                );
            }
        }
    }
}

#[test]
fn full_core_pipeline_completes_completely_offline() {
    let dir = TempDir::new().unwrap();
    let ds = sfo_testdata::generate_dataset(dir.path()).unwrap();

    // Scan -> Dedup -> Organize (dry-run & execute) -> Undo, seluruhnya lokal tanpa jaringan.
    let scanned = scan(
        &ScanConfig::new(vec![ds.root.clone()])
            .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO)),
        &ScanControl::new(),
        None,
    )
    .unwrap();

    let dedup = find_duplicates(
        scanned.entries.clone(),
        &DedupConfig::default(),
        None,
        &ScanControl::new(),
    )
    .unwrap();
    assert_eq!(dedup.groups.len(), 1);

    let target_root = dir.path().join("SortedOffline");
    let plan = build_plan(&scanned.entries, &target_root, &OrganizerRules::default()).unwrap();

    let history = HistoryStore::open_in_memory().unwrap();
    let dry = execute_organize_plan(
        &plan,
        &scanned.entries,
        &ExecutionConfig::default(),
        &history,
        &ScanControl::new(),
    )
    .unwrap();
    assert!(dry.dry_run);

    let live = execute_organize_plan(
        &plan,
        &scanned.entries,
        &ExecutionConfig::default().with_dry_run(false),
        &history,
        &ScanControl::new(),
    )
    .unwrap();
    assert!(live.succeeded > 0);

    let batch_id = live.batch_id.unwrap();
    let undone = undo_batch(
        &history,
        batch_id,
        &SafetyPolicy::default(),
        &RetryPolicy::default(),
    )
    .unwrap();
    assert_eq!(undone.undone, live.succeeded);
}
