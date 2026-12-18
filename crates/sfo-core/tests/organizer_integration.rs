//! Test properti dan integrasi untuk modul `organizer` (Epik 3).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::{self, File};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use proptest::prelude::*;
use sfo_core::{
    build_plan, render_template, CategoryMap, DateFormat, FileEntry, FileId, FileKind,
    OrganizerRules, SkipReason, TemplateContext, MAX_COMPONENT_BYTES,
};
use tempfile::TempDir;

fn make_entry(path: PathBuf, days_since_epoch: u64, ino: u64) -> FileEntry {
    FileEntry {
        kind: FileKind::from_path(&path),
        path,
        size: 2048,
        modified: UNIX_EPOCH + Duration::from_secs(days_since_epoch * 86_400),
        created: None,
        file_id: FileId::new(1, ino),
    }
}

// Property test (DESAIN.md bagian 12): template selalu menghasilkan path relatif valid,
// tanpa `..`, tanpa karakter terlarang, dan setiap komponen <= 255 byte.
proptest! {
    #[test]
    fn template_always_produces_safe_bounded_relative_path(
        template in ".*",
        name in ".*",
        category in ".*"
    ) {
        let ctx = TemplateContext {
            year: "2026".to_owned(),
            month: "12".to_owned(),
            day: "18".to_owned(),
            ext: "pdf".to_owned(),
            name,
            category,
        };
        if let Some(rendered) = render_template(&template, &ctx) {
            prop_assert!(!rendered.is_absolute());
            for comp in rendered.components() {
                match comp {
                    Component::Normal(seg) => {
                        let s = seg.to_string_lossy();
                        prop_assert!(s.len() <= MAX_COMPONENT_BYTES);
                        prop_assert!(!s.contains(".."));
                        prop_assert!(!s.chars().any(|c| matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*')));
                    }
                    _ => prop_assert!(false, "komponen tidak aman terdeteksi: {:?}", comp),
                }
            }
        }
    }
}

#[test]
fn dry_run_builds_category_and_date_plan_without_touching_disk() {
    let dir = TempDir::new().unwrap();
    let src_dir = dir.path().join("Downloads");
    let target_dir = dir.path().join("Sorted");
    fs::create_dir_all(&src_dir).unwrap();

    let src_file = src_dir.join("foto.jpg");
    File::create(&src_file).unwrap().write_all(b"img").unwrap();

    // 2026-12-18 = 20805 hari sejak epoch
    let entries = vec![make_entry(src_file.clone(), 20_805, 1)];
    let rules = OrganizerRules::default().with_date_format(DateFormat::YearMonthDay);

    let plan = build_plan(&entries, &target_dir, &rules).unwrap();

    assert_eq!(plan.summary.total, 1);
    assert_eq!(plan.summary.planned_moves, 1);
    assert_eq!(plan.summary.conflicts_resolved, 0);
    assert_eq!(plan.summary.skipped, 0);
    assert_eq!(
        plan.plans[0].to,
        target_dir.join("Gambar/2026/12/18/foto.jpg")
    );
    assert!(plan.plans[0].is_active());

    // Pastikan dry-run tidak membuat folder tujuan ataupun memindahkan berkas asli.
    assert!(src_file.exists());
    assert!(!target_dir.exists());
}

#[test]
fn conflict_resolution_appends_numeric_suffix_for_disk_and_batch_collisions() {
    let dir = TempDir::new().unwrap();
    let target_dir = dir.path().join("Sorted");

    // Buat berkas yang sudah ada di disk agar memicu konflik `_1`.
    let existing = target_dir.join("Dokumen/2026/12/laporan.pdf");
    fs::create_dir_all(existing.parent().unwrap()).unwrap();
    File::create(&existing).unwrap().write_all(b"old").unwrap();

    // Dua berkas di batch yang sama dengan nama identik -> harus jadi `_1` dan `_2`.
    let entries = vec![
        make_entry(dir.path().join("a/laporan.pdf"), 20_805, 1),
        make_entry(dir.path().join("b/laporan.pdf"), 20_805, 2),
    ];

    let plan = build_plan(&entries, &target_dir, &OrganizerRules::default()).unwrap();

    assert_eq!(plan.summary.planned_moves, 2);
    assert_eq!(plan.summary.conflicts_resolved, 2);
    assert_eq!(
        plan.plans[0].to,
        target_dir.join("Dokumen/2026/12/laporan_1.pdf")
    );
    assert!(plan.plans[0].conflict_resolved);
    assert_eq!(
        plan.plans[1].to,
        target_dir.join("Dokumen/2026/12/laporan_2.pdf")
    );
    assert!(plan.plans[1].conflict_resolved);
}

#[test]
fn already_in_place_file_is_skipped_and_protected_from_overwrite() {
    let dir = TempDir::new().unwrap();
    let target_dir = dir.path().join("Sorted");
    let in_place = target_dir.join("Dokumen/2026/12/catatan.txt");

    let entries = vec![
        make_entry(in_place.clone(), 20_805, 1),
        make_entry(dir.path().join("incoming/catatan.txt"), 20_805, 2),
    ];

    let plan = build_plan(&entries, &target_dir, &OrganizerRules::default()).unwrap();

    assert_eq!(plan.summary.skipped, 1);
    assert_eq!(plan.plans[0].skip_reason, Some(SkipReason::AlreadyInPlace));
    assert_eq!(plan.summary.planned_moves, 1);
    assert_eq!(plan.summary.conflicts_resolved, 1);
    assert_eq!(
        plan.plans[1].to,
        target_dir.join("Dokumen/2026/12/catatan_1.txt")
    );
}

#[test]
fn custom_template_and_category_map_work_together() {
    let dir = TempDir::new().unwrap();
    let target_dir = dir.path().join("Archive");

    let mut categories = CategoryMap::default();
    categories.set_extension("customdoc", FileKind::Dokumen);
    categories.set_folder_name(FileKind::Dokumen, "Docs");

    let rules = OrganizerRules::default()
        .with_categories(categories)
        .with_custom_template("{category}/{year}/{ext}/{name}");

    let entries = vec![make_entry(
        Path::new("/tmp/berkas.customdoc").to_path_buf(),
        20_805,
        1,
    )];
    let plan = build_plan(&entries, &target_dir, &rules).unwrap();

    assert_eq!(plan.plans[0].rule_id, "custom_template");
    assert_eq!(
        plan.plans[0].to,
        target_dir.join("Docs/2026/customdoc/berkas.customdoc")
    );
}
