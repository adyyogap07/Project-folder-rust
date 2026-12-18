//! Test properti (T2.8) dan test akurasi integrasi (T2.9) untuk `dedup`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::{self, File};
use std::io::{Cursor, Write};
use std::path::Path;

use proptest::prelude::*;
use sfo_core::dedup::compute_partial_hash_from_reader;
use sfo_core::{
    find_duplicates, scan, DedupConfig, HashCache, MasterPolicy, MatchMode, ScanConfig,
    ScanControl, ScanFilter, MIN_SIZE_ZERO,
};
use tempfile::TempDir;

fn write_bytes(path: &Path, data: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let mut f = File::create(path).unwrap();
    f.write_all(data).unwrap();
}

// T2.8: Property test — hash parsial tidak pernah menghasilkan false negative untuk file identik.
proptest! {
    #[test]
    fn partial_hash_never_has_false_negative_for_identical_content(
        data in proptest::collection::vec(any::<u8>(), 0..20_000)
    ) {
        let clone = data.clone();
        let len = data.len() as u64;
        let h1 = compute_partial_hash_from_reader(&mut Cursor::new(&data), len).unwrap();
        let h2 = compute_partial_hash_from_reader(&mut Cursor::new(&clone), len).unwrap();
        prop_assert_eq!(h1, h2);
    }
}

// T2.9: Test akurasi — nol false positive pada berkas identik vs berbeda 1 byte di awal/tengah/akhir.
#[test]
fn zero_false_positives_with_single_byte_differences() {
    let dir = TempDir::new().unwrap();
    let base = vec![0x33u8; 32_768]; // 32 KB (> 8 KB jendela hash parsial)

    let mut diff_head = base.clone();
    diff_head[0] = 0x34;

    let mut diff_middle = base.clone();
    diff_middle[16_384] = 0x34; // lolos hash parsial, harus ditolak hash penuh!

    let mut diff_tail = base.clone();
    diff_tail[32_767] = 0x34;

    write_bytes(&dir.path().join("orig.bin"), &base);
    write_bytes(&dir.path().join("copy.bin"), &base);
    write_bytes(&dir.path().join("diff_head.bin"), &diff_head);
    write_bytes(&dir.path().join("diff_middle.bin"), &diff_middle);
    write_bytes(&dir.path().join("diff_tail.bin"), &diff_tail);

    let scan_cfg = ScanConfig::new(vec![dir.path().to_path_buf()])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));
    let scanned = scan(&scan_cfg, &ScanControl::new(), None).unwrap();

    let result = find_duplicates(
        scanned.entries,
        &DedupConfig::default(),
        None,
        &ScanControl::new(),
    )
    .unwrap();

    assert_eq!(result.groups.len(), 1);
    assert_eq!(result.groups[0].files.len(), 2);
    assert_eq!(result.groups[0].reclaimable_bytes(), 32_768);
    assert_eq!(result.total_reclaimable_bytes, 32_768);
}

#[test]
fn hardlinks_are_marked_and_not_counted_as_reclaimable_duplicates() {
    let dir = TempDir::new().unwrap();
    let data = vec![0x7Au8; 16_384];

    // Kasus A: hanya hardlink saja tanpa salinan fisik kedua -> bukan grup duplikat.
    let solo_a = dir.path().join("solo_a.bin");
    let solo_b = dir.path().join("solo_b.bin");
    write_bytes(&solo_a, &vec![0x11u8; 10_000]);
    fs::hard_link(&solo_a, &solo_b).unwrap();

    // Kasus B: 2 salinan fisik + 1 hardlink dari salinan pertama -> 1 grup, hanya 1 salinan bisa dibebaskan.
    let real_1 = dir.path().join("docs/foto.jpg");
    let real_1_link = dir.path().join("pics/foto_link.jpg");
    let real_2 = dir.path().join("downloads/foto (1).jpg");
    write_bytes(&real_1, &data);
    fs::create_dir_all(real_1_link.parent().unwrap()).unwrap();
    fs::hard_link(&real_1, &real_1_link).unwrap();
    write_bytes(&real_2, &data);

    let scan_cfg = ScanConfig::new(vec![dir.path().to_path_buf()])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));
    let scanned = scan(&scan_cfg, &ScanControl::new(), None).unwrap();

    let dedup_cfg = DedupConfig::default().with_master_policy(
        MasterPolicy::default().with_priority_folders(vec![dir.path().join("docs")]),
    );
    let result = find_duplicates(scanned.entries, &dedup_cfg, None, &ScanControl::new()).unwrap();

    assert_eq!(result.groups.len(), 1);
    let group = &result.groups[0];
    assert_eq!(group.files.len(), 3);
    assert_eq!(group.hardlinks.len(), 1);
    assert_eq!(group.reclaimable_bytes(), 16_384);
    assert_eq!(group.files[group.master].path, real_1);
}

#[test]
fn name_and_content_mode_ignores_same_content_with_different_names() {
    let dir = TempDir::new().unwrap();
    let payload = vec![0xABu8; 12_000];

    write_bytes(&dir.path().join("a/report.pdf"), &payload);
    write_bytes(&dir.path().join("b/report.pdf"), &payload);
    write_bytes(&dir.path().join("c/other_name.pdf"), &payload);

    let scan_cfg = ScanConfig::new(vec![dir.path().to_path_buf()])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));
    let scanned = scan(&scan_cfg, &ScanControl::new(), None).unwrap();

    let dedup_cfg = DedupConfig::default().with_match_mode(MatchMode::NameAndContent);
    let result = find_duplicates(scanned.entries, &dedup_cfg, None, &ScanControl::new()).unwrap();

    assert_eq!(result.groups.len(), 1);
    assert_eq!(result.groups[0].files.len(), 2);
}

#[test]
fn sqlite_hash_cache_persists_and_reuses_hashes_across_runs() {
    let dir = TempDir::new().unwrap();
    let payload = vec![0xCDu8; 24_000];
    write_bytes(&dir.path().join("one.bin"), &payload);
    write_bytes(&dir.path().join("two.bin"), &payload);

    let db_path = dir.path().join("sfo_cache.db");
    let cache = HashCache::open(&db_path).unwrap();

    let scan_cfg = ScanConfig::new(vec![dir.path().to_path_buf()]).with_filter(
        ScanFilter::default()
            .with_min_size(MIN_SIZE_ZERO)
            .with_extensions(["bin"]),
    );
    let scanned = scan(&scan_cfg, &ScanControl::new(), None).unwrap();

    // Run 1: mengisi cache.
    let res1 = find_duplicates(
        scanned.entries.clone(),
        &DedupConfig::default(),
        Some(&cache),
        &ScanControl::new(),
    )
    .unwrap();
    assert_eq!(res1.groups.len(), 1);

    // Pastikan cache berisi hash parsial dan hash penuh untuk berkas pertama.
    assert!(cache.get_partial(&scanned.entries[0]).unwrap().is_some());
    assert!(cache.get_full(&scanned.entries[0]).unwrap().is_some());

    // Run 2: membaca dari cache dan menghasilkan hash grup identik.
    let res2 = find_duplicates(
        scanned.entries,
        &DedupConfig::default(),
        Some(&cache),
        &ScanControl::new(),
    )
    .unwrap();
    assert_eq!(res2.groups.len(), 1);
    assert_eq!(res1.groups[0].hash, res2.groups[0].hash);
}
