//! Test integrasi fitur lanjutan: EXIF date (T3.9), aturan regex (T3.10),
//! perceptual hash pHash (T2.11), dan penggantian hardlink + undo (T4.16).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::Path;

use image::{imageops::FilterType, DynamicImage, ImageBuffer, Rgb};
use sfo_core::platform::get_file_id;
use sfo_core::{
    build_plan, execute_dedup_hardlink, find_duplicates, find_similar_images, scan, undo_batch,
    DateFormat, DateSource, DedupConfig, ExecutionConfig, HardlinkReplacement, HistoryStore,
    MasterPolicy, OrganizerRules, RegexRule, RetryPolicy, SafetyPolicy, ScanConfig, ScanControl,
    ScanFilter, SfoError, DEFAULT_PHASH_MAX_DISTANCE, MIN_SIZE_ZERO,
};
use tempfile::TempDir;

#[test]
fn exif_date_rule_uses_exif_for_images_and_falls_back_to_mtime() {
    let dir = TempDir::new().unwrap();
    let src_dir = dir.path().join("Photos");
    let dst_dir = dir.path().join("Sorted");
    fs::create_dir_all(&src_dir).unwrap();

    let with_exif = src_dir.join("camera.jpg");
    let without_exif = src_dir.join("plain.jpg");
    fs::write(&with_exif, sfo_testdata::minimal_jpeg_with_exif()).unwrap();
    fs::write(&without_exif, sfo_testdata::minimal_jpeg_without_exif()).unwrap();

    let scanned = scan(
        &ScanConfig::new(vec![src_dir])
            .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO)),
        &ScanControl::new(),
        None,
    )
    .unwrap();

    let rules = OrganizerRules::default()
        .with_date_source(DateSource::Exif)
        .with_date_format(DateFormat::YearMonthDay);
    let plan = build_plan(&scanned.entries, &dst_dir, &rules).unwrap();

    let exif_plan = plan.plans.iter().find(|p| p.from == with_exif).unwrap();
    assert_eq!(exif_plan.to, dst_dir.join("Gambar/2025/06/15/camera.jpg"));

    // Gambar tanpa EXIF tidak crash dan jatuh kembali ke mtime.
    let plain_plan = plan.plans.iter().find(|p| p.from == without_exif).unwrap();
    assert!(plain_plan.is_active());
}

#[test]
fn regex_rules_route_matching_filenames_and_reject_invalid_patterns() {
    assert!(RegexRule::new("bad", "[unclosed", "Out/{name}").is_err());

    let dir = TempDir::new().unwrap();
    let src_dir = dir.path().join("Inbox");
    let dst_dir = dir.path().join("Sorted");
    fs::create_dir_all(&src_dir).unwrap();

    let matched = src_dir.join("IMG_2024_08_pantai.jpg");
    let unmatched = src_dir.join("catatan.txt");
    fs::write(&matched, b"foto").unwrap();
    fs::write(&unmatched, b"teks").unwrap();

    let scanned = scan(
        &ScanConfig::new(vec![src_dir])
            .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO)),
        &ScanControl::new(),
        None,
    )
    .unwrap();

    let regex_rule = RegexRule::new(
        "kamera",
        r"^IMG_(\d{4})_(\d{2})_.*\.jpg$",
        "Kamera/$1/$2/{name}",
    )
    .unwrap();
    let rules = OrganizerRules::default()
        .with_custom_template("Umum/{name}")
        .with_regex_rules(vec![regex_rule]);

    let plan = build_plan(&scanned.entries, &dst_dir, &rules).unwrap();

    let p_match = plan.plans.iter().find(|p| p.from == matched).unwrap();
    assert_eq!(p_match.rule_id, "regex:kamera");
    assert_eq!(
        p_match.to,
        dst_dir.join("Kamera/2024/08/IMG_2024_08_pantai.jpg")
    );

    let p_other = plan.plans.iter().find(|p| p.from == unmatched).unwrap();
    assert_eq!(p_other.rule_id, "custom_template");
    assert_eq!(p_other.to, dst_dir.join("Umum/catatan.txt"));
}

#[test]
fn phash_groups_resized_similar_images_and_excludes_different_images() {
    let dir = TempDir::new().unwrap();
    let img_a = dir.path().join("a_full.png");
    let img_b = dir.path().join("b_resized.jpg");
    let img_c = dir.path().join("c_checker.png");

    let scene = DynamicImage::ImageRgb8(ImageBuffer::from_fn(96, 96, |x, y| {
        let fx = f64::from(x) / 96.0;
        let fy = f64::from(y) / 96.0;
        let wave = ((fx * 7.0).sin() + (fy * 5.0).cos() + ((fx + fy) * 9.0).sin()) * 42.0 + 128.0;
        let block = if (x > 20 && x < 54) && (y > 24 && y < 68) {
            55.0
        } else {
            0.0
        };
        let r = (wave + block).clamp(0.0, 255.0) as u8;
        let g = (wave * 0.8 + f64::from(x)).clamp(0.0, 255.0) as u8;
        let b = (220.0 - wave * 0.5).clamp(0.0, 255.0) as u8;
        Rgb([r, g, b])
    }));
    scene.save(&img_a).unwrap();
    scene
        .resize_exact(48, 48, FilterType::Triangle)
        .save(&img_b)
        .unwrap();

    let checker = DynamicImage::ImageRgb8(ImageBuffer::from_fn(96, 96, |x, y| {
        let v = if ((x / 8) + (y / 8)) % 2 == 0 {
            240
        } else {
            15
        };
        Rgb([v, 255 - v, 200])
    }));
    checker.save(&img_c).unwrap();

    let scanned = scan(
        &ScanConfig::new(vec![dir.path().to_path_buf()])
            .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO)),
        &ScanControl::new(),
        None,
    )
    .unwrap();

    let similar = find_similar_images(
        &scanned.entries,
        DEFAULT_PHASH_MAX_DISTANCE,
        &MasterPolicy::default(),
        None,
    )
    .unwrap();

    assert_eq!(similar.len(), 1);
    assert_eq!(similar[0].files.len(), 2);
    let paths: Vec<&Path> = similar[0].files.iter().map(|f| f.path.as_path()).collect();
    assert!(paths.contains(&img_a.as_path()));
    assert!(paths.contains(&img_b.as_path()));
    assert!(!paths.contains(&img_c.as_path()));
}

#[test]
fn hardlink_replacement_requires_confirmation_verifies_hash_and_supports_undo() {
    let dir = TempDir::new().unwrap();
    let payload = vec![0x99u8; 16_384];
    let master_path = dir.path().join("docs/master.bin");
    let dup_path = dir.path().join("downloads/master (1).bin");
    fs::create_dir_all(master_path.parent().unwrap()).unwrap();
    fs::create_dir_all(dup_path.parent().unwrap()).unwrap();
    fs::write(&master_path, &payload).unwrap();
    fs::write(&dup_path, &payload).unwrap();

    let scanned = scan(
        &ScanConfig::new(vec![dir.path().to_path_buf()])
            .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO)),
        &ScanControl::new(),
        None,
    )
    .unwrap();
    let dedup = find_duplicates(
        scanned.entries,
        &DedupConfig::default().with_master_policy(
            MasterPolicy::default().with_priority_folders(vec![dir.path().join("docs")]),
        ),
        None,
        &ScanControl::new(),
    )
    .unwrap();
    assert_eq!(dedup.groups.len(), 1);

    let group = &dedup.groups[0];
    let dup_idx = usize::from(group.master == 0);
    let replacements = vec![HardlinkReplacement {
        master: group.files[group.master].clone(),
        duplicate: group.files[dup_idx].clone(),
        expected_hash: group.hash,
    }];

    let history = HistoryStore::open_in_memory().unwrap();
    let live_cfg = ExecutionConfig::default().with_dry_run(false);

    // 1. Tanpa konfirmasi peringatan terpisah -> wajib ditolak!
    let denied = execute_dedup_hardlink(
        &replacements,
        false,
        &live_cfg,
        &history,
        &ScanControl::new(),
    )
    .unwrap_err();
    assert!(matches!(denied, SfoError::SafetyViolation(_)));

    // 2. Dengan konfirmasi terpisah -> ganti dengan hardlink!
    let ok = execute_dedup_hardlink(
        &replacements,
        true,
        &live_cfg,
        &history,
        &ScanControl::new(),
    )
    .unwrap();
    assert_eq!(ok.succeeded, 1);
    assert_eq!(
        get_file_id(&master_path).unwrap(),
        get_file_id(&dup_path).unwrap()
    );

    // 3. Undo batch memisahkan kembali hardlink menjadi salinan independen!
    let batch_id = ok.batch_id.unwrap();
    let undone = undo_batch(
        &history,
        batch_id,
        &SafetyPolicy::default(),
        &RetryPolicy::default(),
    )
    .unwrap();
    assert_eq!(undone.undone, 1);
    assert_ne!(
        get_file_id(&master_path).unwrap(),
        get_file_id(&dup_path).unwrap()
    );
    assert_eq!(fs::read(&dup_path).unwrap(), payload);
}
