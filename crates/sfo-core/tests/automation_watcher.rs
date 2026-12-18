//! Test integrasi untuk Epik 11: Penjadwalan (T11.1), Watcher + Debounce (T11.2),
//! dan Profile Disetujui (T11.3).

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use sfo_core::automation::{
    build_windows_schtasks_create_args, build_windows_schtasks_delete_args, merge_crontab_entry,
    remove_crontab_entry,
};
use sfo_core::{
    DebounceTracker, FolderWatcher, HistoryStore, OrganizerRules, ScheduleCadence,
    ScheduledScanTask, SfoError, WatchConfig, Weekday,
};
use tempfile::TempDir;

#[test]
fn schedule_validates_inputs_and_generates_cron_and_schtasks() {
    let valid_task = ScheduledScanTask {
        task_name: "scan_malam".to_owned(),
        executable: PathBuf::from("/usr/bin/sfo"),
        roots: vec![PathBuf::from("/home/user/Downloads")],
        min_size: 1_048_576,
        dedupe: true,
        db_dir: None,
        cadence: ScheduleCadence::Weekly {
            weekday: Weekday::Fri,
            hour: 22,
            minute: 15,
        },
    };
    assert!(valid_task.validate().is_ok());

    let cron_text = merge_crontab_entry("0 3 * * * /bin/echo ok\n", &valid_task).unwrap();
    assert!(cron_text.contains("15 22 * * 5"));
    assert!(cron_text.contains("# sfo-managed:scan_malam"));
    assert_eq!(
        remove_crontab_entry(&cron_text, "scan_malam").unwrap(),
        "0 3 * * * /bin/echo ok\n"
    );

    let win_args = build_windows_schtasks_create_args(&valid_task).unwrap();
    assert!(win_args.contains(&"SFO\\scan_malam".to_owned()));
    assert!(win_args.contains(&"FRI".to_owned()));
    assert!(build_windows_schtasks_delete_args("scan_malam")
        .unwrap()
        .contains(&"SFO\\scan_malam".to_owned()));

    // Nama tugas dengan karakter injeksi harus ditolak.
    let mut bad_name = valid_task.clone();
    bad_name.task_name = "bad;rm -rf /".to_owned();
    assert!(matches!(
        bad_name.validate().unwrap_err(),
        SfoError::InvalidConfig(_)
    ));
}

#[test]
fn watcher_rejects_unapproved_or_missing_profiles() {
    let dir = TempDir::new().unwrap();
    let watch_dir = dir.path().join("Inbox");
    let target_dir = dir.path().join("Sorted");
    fs::create_dir_all(&watch_dir).unwrap();

    let history = Arc::new(HistoryStore::open_in_memory().unwrap());
    history
        .save_profile("Disetujui", &OrganizerRules::default())
        .unwrap();

    // 1. `profile_approved_by_user == false` wajib ditolak (T11.3).
    let cfg_unapproved = WatchConfig::new(vec![watch_dir.clone()], target_dir.clone(), "Disetujui");
    let err = FolderWatcher::new(cfg_unapproved, Arc::clone(&history))
        .err()
        .unwrap();
    assert!(matches!(err, SfoError::SafetyViolation(_)));

    // 2. Profile yang tidak tersimpan wajib ditolak.
    let mut cfg_missing = WatchConfig::new(vec![watch_dir], target_dir, "TidakAda");
    cfg_missing.profile_approved_by_user = true;
    let err = FolderWatcher::new(cfg_missing, history).err().unwrap();
    assert!(matches!(err, SfoError::InvalidConfig(_)));
}

#[test]
fn watcher_auto_organizes_only_after_debounce_with_approved_profile() {
    let dir = TempDir::new().unwrap();
    let watch_dir = dir.path().join("Inbox");
    let target_dir = dir.path().join("Sorted");
    fs::create_dir_all(&watch_dir).unwrap();

    let history = Arc::new(HistoryStore::open_in_memory().unwrap());
    let rules = OrganizerRules::default().with_custom_template("{category}/{name}");
    history.save_profile("InboxAuto", &rules).unwrap();

    let mut cfg = WatchConfig::new(vec![watch_dir.clone()], target_dir.clone(), "InboxAuto");
    cfg.profile_approved_by_user = true;
    cfg.dry_run = false;
    cfg.min_size = 0;
    cfg.debounce = Duration::from_millis(80);
    cfg.stability_delay = Duration::from_millis(80);

    let mut watcher = FolderWatcher::new(cfg, Arc::clone(&history)).unwrap();

    // Tulis file sementara `.crdownload` -> harus diabaikan, dan file valid `.pdf` -> harus dipindahkan!
    let temp_download = watch_dir.join("unduhan.pdf.crdownload");
    let real_pdf = watch_dir.join("kontrak.pdf");
    fs::write(&temp_download, b"partial").unwrap();
    fs::write(&real_pdf, b"pdf final").unwrap();

    // Tunggu beberapa siklus poll agar notify event + debounce + stability selesai.
    let mut moved = false;
    for _ in 0..25 {
        thread::sleep(Duration::from_millis(60));
        if let Some(summary) = watcher.poll_once().unwrap() {
            if summary.succeeded > 0 {
                moved = true;
                break;
            }
        }
    }

    assert!(
        moved,
        "file valid seharusnya selesai dipindahkan setelah debounce"
    );
    assert!(
        temp_download.exists(),
        "berkas unduhan parsial tidak boleh disentuh"
    );
    assert!(!real_pdf.exists());
    assert!(target_dir.join("Dokumen/kontrak.pdf").exists());
}

#[test]
fn debounce_tracker_resets_when_file_size_changes() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("streaming.bin");
    fs::write(&file, b"part1").unwrap();

    let t0 = Instant::now();
    let mut tracker = DebounceTracker::default();
    tracker.record_event(file.clone(), t0);

    let debounce = Duration::from_millis(100);
    let stability = Duration::from_millis(100);

    // Poll pertama mengambil snapshot awal ("part1").
    assert!(tracker
        .poll_ready(t0 + Duration::from_millis(120), debounce, stability)
        .is_empty());

    // Penulis menambah isi file sebelum stability_delay terpenuhi -> harus reset stability, belum siap!
    fs::write(&file, b"part1_part2").unwrap();
    assert!(tracker
        .poll_ready(t0 + Duration::from_millis(250), debounce, stability)
        .is_empty());

    // Setelah tidak ada lagi perubahan selama stability_delay -> baru siap!
    let ready = tracker.poll_ready(t0 + Duration::from_millis(400), debounce, stability);
    assert_eq!(ready, vec![file]);
}
