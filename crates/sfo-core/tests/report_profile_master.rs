//! Test integrasi untuk modul Report (T6.1), Profile (T6.2, T6.3, T3.11),
//! dan Pemilihan Master Lanjutan (T6.4).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use sfo_core::dedup::select_master;
use sfo_core::{
    build_plan, export_dedup_report, export_organize_report, export_profile_json,
    export_profile_to_file, export_scan_report, find_duplicates, import_profile_from_file,
    import_profile_json, scan, write_report_file, DateFormat, DateSource, DedupConfig, FileEntry,
    FileId, FileKind, HistoryStore, MasterPolicy, OrganizerProfile, OrganizerRules, ReportFormat,
    ScanConfig, ScanControl, ScanFilter, MIN_SIZE_ZERO,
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
fn report_module_exports_csv_and_json_for_scan_dedup_and_organizer() {
    let dir = TempDir::new().unwrap();
    let payload = vec![0x55u8; 8_192];
    write_file(&dir.path().join("a/foto, satu.jpg"), &payload);
    write_file(&dir.path().join("b/foto_dup.jpg"), &payload);

    let scan_cfg = ScanConfig::new(vec![dir.path().to_path_buf()])
        .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));
    let scan_res = scan(&scan_cfg, &ScanControl::new(), None).unwrap();

    // 1. Scan report CSV & JSON.
    let scan_csv = export_scan_report(&scan_res, ReportFormat::Csv).unwrap();
    assert!(scan_csv.starts_with("path,size,modified_unix,kind,device,inode\n"));
    assert!(scan_csv.contains("\"")); // quotes escaping untuk koma/kutip pada nama berkas

    let scan_json = export_scan_report(&scan_res, ReportFormat::Json).unwrap();
    let scan_parsed: serde_json::Value = serde_json::from_str(&scan_json).unwrap();
    assert_eq!(scan_parsed["files"].as_array().unwrap().len(), 2);

    // 2. Dedup report CSV & JSON.
    let dedup_res = find_duplicates(
        scan_res.entries.clone(),
        &DedupConfig::default(),
        None,
        &ScanControl::new(),
    )
    .unwrap();
    let dedup_csv = export_dedup_report(&dedup_res, ReportFormat::Csv).unwrap();
    assert!(dedup_csv.contains("master"));
    assert!(dedup_csv.contains("duplicate"));

    let dedup_json = export_dedup_report(&dedup_res, ReportFormat::Json).unwrap();
    let dedup_parsed: serde_json::Value = serde_json::from_str(&dedup_json).unwrap();
    assert_eq!(dedup_parsed["total_groups"], 1);

    // 3. Organizer report CSV & JSON + tulis ke berkas.
    let plan = build_plan(
        &scan_res.entries,
        &dir.path().join("Sorted"),
        &OrganizerRules::default(),
    )
    .unwrap();
    let org_csv = export_organize_report(&plan, ReportFormat::Csv).unwrap();
    assert!(org_csv.starts_with("from,to,rule_id,conflict_resolved,skip_reason\n"));

    let org_json = export_organize_report(&plan, ReportFormat::Json).unwrap();
    let out_file = dir.path().join("reports/org.json");
    write_report_file(&out_file, &org_json).unwrap();
    assert_eq!(fs::read_to_string(&out_file).unwrap(), org_json);
}

#[test]
fn profile_sqlite_crud_and_json_import_export_work() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("profiles.db");
    let store = HistoryStore::open(&db_path).unwrap();

    let rules = OrganizerRules::default()
        .with_date_source(DateSource::Created)
        .with_date_format(DateFormat::YearMonthDay)
        .with_custom_template("{category}/{year}/{month}/{name}");

    // Simpan & daftar profile (T6.2).
    store.save_profile("Foto Studio", &rules).unwrap();
    let list = store.list_profiles().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "Foto Studio");

    // Muat profile.
    let loaded = store.load_profile("Foto Studio").unwrap();
    assert_eq!(loaded.rules, rules);

    // Ganti nama profile.
    store
        .rename_profile("Foto Studio", "Foto Studio 2026")
        .unwrap();
    assert!(store.load_profile("Foto Studio").is_err());
    let renamed = store.load_profile("Foto Studio 2026").unwrap();
    assert_eq!(renamed.name, "Foto Studio 2026");

    // Ekspor & impor JSON ke file (T6.3).
    let json_path = dir.path().join("export/profile.json");
    export_profile_to_file(&json_path, &renamed).unwrap();
    let imported = import_profile_from_file(&json_path).unwrap();
    assert_eq!(imported.name, "Foto Studio 2026");
    assert_eq!(imported.rules, rules);

    let json_str =
        export_profile_json(&OrganizerProfile::new("Salin", rules.clone()).unwrap()).unwrap();
    let imported_mem = import_profile_json(&json_str).unwrap();
    assert_eq!(imported_mem.name, "Salin");

    // Hapus profile.
    assert!(store.delete_profile("Foto Studio 2026").unwrap());
    assert!(!store.delete_profile("Foto Studio 2026").unwrap());
    assert!(store.list_profiles().unwrap().is_empty());
}

#[test]
fn advanced_master_selection_uses_deprioritized_folders_and_name_patterns() {
    let mk = |path: &str, secs: u64, ino: u64| FileEntry {
        path: PathBuf::from(path),
        size: 1024,
        modified: UNIX_EPOCH + Duration::from_secs(secs),
        created: None,
        kind: FileKind::Dokumen,
        file_id: FileId::new(1, ino),
    };

    // File di folder deprioritas `Downloads` lebih tua, tetapi harus kalah dari folder normal `Work`.
    let files = vec![
        mk("/Users/a/Downloads/proposal.pdf", 100, 1),
        mk("/Users/a/Work/proposal_draft.pdf", 300, 2),
        mk("/Users/a/Work/proposal_final.pdf", 400, 3),
    ];

    let policy = MasterPolicy::default()
        .with_deprioritized_folders(vec![PathBuf::from("/Users/a/Downloads")])
        .with_preferred_name_patterns(["final"])
        .with_avoid_name_patterns(["draft"]);

    let master_idx = select_master(&files, &[], &policy);
    assert_eq!(master_idx, 2);
}
