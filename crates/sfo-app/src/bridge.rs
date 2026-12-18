//! Jembatan UI ke `sfo-core` (T5.3): menangani command UI → core dan event core → UI.
//!
//! Seluruh fungsi jembatan bersifat murni Rust dan tidak bergantung langsung pada
//! window Tauri, sehingga alur end-to-end dapat diuji secara otomatis lewat `cargo test`.

use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

use crossbeam_channel::{unbounded, Sender};
use serde::{Deserialize, Serialize};
use sfo_core::dedup::select_master;
use sfo_core::{
    build_plan, check_storage_warning, execute_dedup_hardlink, execute_dedup_trash,
    execute_organize_plan, export_dedup_report, export_organize_report, export_profile_json,
    export_scan_report, find_duplicates, find_similar_images, import_profile_json, scan,
    undo_batch, write_report_file, CategoryMap, DateFormat, DateSource, DedupConfig,
    ExecutionConfig, MasterPolicy, MatchMode, OrganizerProfile, OrganizerRules, ProfileSummary,
    RegexRule, ReportFormat, Result, RetryPolicy, SafetyPolicy, ScanConfig, ScanControl, ScanEvent,
    ScanFilter, SfoError, StorageWarning,
};

use crate::state::{
    AppSettings, AppState, BatchDto, ConfirmationInfo, DuplicateSliceDto, ExecutionSummaryDto,
    OperationDto, PreviewSliceDto, SimilarFileDto, SimilarGroupDto, UiEvent, UndoSummaryDto,
};

/// Permintaan pemindaian dari UI (T5.5).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ScanRequest {
    pub roots: Vec<String>,
    pub min_size: u64,
    pub exclude_patterns: Vec<String>,
    pub extensions: Vec<String>,
    pub include_subfolders: bool,
    pub follow_symlinks: bool,
}

/// Permintaan penyusunan rencana Organizer dari UI (T5.7, T3.9, T3.10).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct OrganizeRequest {
    pub target_root: String,
    pub by_category: bool,
    pub by_date: bool,
    pub date_source: DateSource,
    pub date_format: DateFormat,
    pub custom_template: Option<String>,
    #[serde(default)]
    pub regex_rules: Vec<RegexRule>,
}

/// Permintaan pencarian duplikat dari UI (T5.11, T5.12, T6.4).
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct DedupRequest {
    pub match_mode: MatchMode,
    pub priority_folders: Vec<String>,
    #[serde(default)]
    pub deprioritized_folders: Vec<String>,
    pub use_created_time: bool,
    #[serde(default)]
    pub preferred_name_patterns: Vec<String>,
    #[serde(default)]
    pub avoid_name_patterns: Vec<String>,
    #[serde(default)]
    pub prefer_shorter_path: bool,
}

/// Jenis laporan yang dapat diekspor ke CSV/JSON (T5.26, T6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ReportKind {
    Scan,
    Organize,
    Duplicates,
}

/// Jembatan command dan event antara UI dan `sfo-core`.
#[derive(Clone)]
pub struct AppBridge {
    pub state: Arc<AppState>,
}

impl AppBridge {
    /// Membuat `AppBridge` baru di atas `AppState`.
    pub fn new(state: Arc<AppState>) -> Self {
        Self { state }
    }

    /// Memeriksa peringatan jaringan (SMB/NFS) atau media USB untuk folder terpilih (T5.6).
    pub fn check_scan_warnings(&self, roots: &[String]) -> Vec<StorageWarning> {
        roots
            .iter()
            .filter_map(|r| check_storage_warning(PathBuf::from(r).as_path()))
            .collect()
    }

    /// Memulai pemindaian di thread latar belakang dan meneruskan event ke `sink` (T5.3, T5.16).
    pub fn start_scan(&self, req: ScanRequest, sink: Sender<UiEvent>) -> Result<()> {
        let control = {
            let mut session = self
                .state
                .session
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if session.is_busy {
                return Err(SfoError::InvalidConfig(
                    "proses lain sedang berjalan; tunggu selesai atau batalkan dulu".to_owned(),
                ));
            }
            session.is_busy = true;
            let ctrl = ScanControl::new();
            session.active_control = Some(ctrl.clone());
            ctrl
        };

        let state = Arc::clone(&self.state);
        thread::spawn(move || {
            let (tx, rx) = unbounded::<ScanEvent>();
            let forward_sink = sink.clone();
            let forwarder = thread::spawn(move || {
                for ev in rx {
                    let ui_ev = match ev {
                        ScanEvent::Warning(w) => UiEvent::ScanWarning(w),
                        ScanEvent::Progress(p) => UiEvent::ScanProgress(p),
                        ScanEvent::Finished(s) => UiEvent::ScanFinished(s),
                    };
                    let _ = forward_sink.send(ui_ev);
                }
            });

            let config = build_scan_config(&req);
            let outcome = scan(&config, &control, Some(&tx));
            drop(tx);
            let _ = forwarder.join();

            let mut session = state
                .session
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            session.is_busy = false;
            session.active_control = None;

            match outcome {
                Ok(res) => {
                    session.scan_result = Some(res);
                    session.organize_plan = None;
                    session.organize_selected.clear();
                    session.dedup_result = None;
                    session.dedup_trash_selected.clear();
                }
                Err(err) => {
                    let _ = sink.send(UiEvent::Error {
                        message: err.to_string(),
                    });
                }
            }
        });

        Ok(())
    }

    /// Menjalankan pemindaian secara sinkron (berguna untuk pengujian dan aksi cepat).
    pub fn run_scan_sync(
        &self,
        req: &ScanRequest,
        sink: Option<&Sender<UiEvent>>,
    ) -> Result<usize> {
        let control = ScanControl::new();
        let config = build_scan_config(req);

        let (tx, rx) = unbounded::<ScanEvent>();
        let result = scan(&config, &control, Some(&tx))?;
        drop(tx);

        if let Some(out) = sink {
            for ev in rx {
                let ui_ev = match ev {
                    ScanEvent::Warning(w) => UiEvent::ScanWarning(w),
                    ScanEvent::Progress(p) => UiEvent::ScanProgress(p),
                    ScanEvent::Finished(s) => UiEvent::ScanFinished(s),
                };
                let _ = out.send(ui_ev);
            }
        }

        let count = result.entries.len();
        let mut session = self
            .state
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        session.scan_result = Some(result);
        session.organize_plan = None;
        session.organize_selected.clear();
        session.dedup_result = None;
        session.dedup_trash_selected.clear();

        Ok(count)
    }

    /// Menjeda pemindaian yang sedang berjalan (T5.16).
    pub fn pause_scan(&self) -> Result<()> {
        let session = self
            .state
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(ctrl) = session.active_control.as_ref() else {
            return Err(SfoError::InvalidConfig(
                "tidak ada pemindaian yang sedang berjalan".to_owned(),
            ));
        };
        ctrl.pause();
        Ok(())
    }

    /// Melanjutkan pemindaian yang dijeda (T5.16).
    pub fn resume_scan(&self) -> Result<()> {
        let session = self
            .state
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(ctrl) = session.active_control.as_ref() else {
            return Err(SfoError::InvalidConfig(
                "tidak ada pemindaian yang sedang berjalan".to_owned(),
            ));
        };
        ctrl.resume();
        Ok(())
    }

    /// Membatalkan pemindaian yang sedang berjalan dan mengirim status "menyelesaikan file saat ini" (T5.17).
    pub fn cancel_scan(&self, sink: Option<&Sender<UiEvent>>) -> Result<()> {
        let session = self
            .state
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(ctrl) = session.active_control.as_ref() else {
            return Err(SfoError::InvalidConfig(
                "tidak ada pemindaian yang sedang berjalan".to_owned(),
            ));
        };
        ctrl.cancel();
        if let Some(out) = sink {
            let _ = out.send(UiEvent::CancelPending {
                message: "Menyelesaikan file saat ini...".to_owned(),
            });
        }
        Ok(())
    }

    /// Menyusun preview Organizer dari hasil scan aktif (T5.7, T5.8).
    pub fn preview_organize(
        &self,
        req: &OrganizeRequest,
        sink: Option<&Sender<UiEvent>>,
    ) -> Result<PreviewSliceDto> {
        let entries = {
            let session = self
                .state
                .session
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let Some(scan_res) = session.scan_result.as_ref() else {
                return Err(SfoError::InvalidConfig(
                    "lakukan pemindaian folder terlebih dahulu".to_owned(),
                ));
            };
            scan_res.entries.clone()
        };

        let rules = build_organizer_rules(req);

        let target_root = PathBuf::from(req.target_root.trim());
        let plan = build_plan(&entries, &target_root, &rules)?;
        let summary = plan.summary.clone();
        let total_rows = plan.plans.len();

        self.state.set_organize_plan(plan);

        if let Some(out) = sink {
            let _ = out.send(UiEvent::OrganizePlanned {
                summary,
                total_rows,
            });
        }

        self.state
            .get_organize_preview_slice(0, 200)
            .ok_or_else(|| SfoError::InvalidConfig("gagal membaca preview organizer".to_owned()))
    }

    /// Mengambil potongan baris preview Organizer untuk virtual scrolling (T5.8).
    pub fn get_organize_preview_slice(
        &self,
        offset: usize,
        limit: usize,
    ) -> Result<PreviewSliceDto> {
        self.state
            .get_organize_preview_slice(offset, limit)
            .ok_or_else(|| SfoError::InvalidConfig("belum ada rencana organizer".to_owned()))
    }

    /// Mengubah status centang satu baris pada tabel preview Organizer.
    pub fn toggle_organize_row(&self, index: usize, selected: bool) -> Result<PreviewSliceDto> {
        {
            let mut session = self
                .state
                .session
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let Some(plan) = session.organize_plan.as_ref() else {
                return Err(SfoError::InvalidConfig(
                    "belum ada rencana organizer".to_owned(),
                ));
            };
            let is_active = plan.plans.get(index).is_some_and(|p| p.is_active());
            if let Some(slot) = session.organize_selected.get_mut(index) {
                *slot = if is_active { selected } else { false };
            }
        }
        self.get_organize_preview_slice(0, 200)
    }

    /// Memilih atau membatalkan seluruh baris aktif pada tabel preview Organizer.
    pub fn set_all_organize_rows(&self, selected: bool) -> Result<PreviewSliceDto> {
        {
            let mut session = self
                .state
                .session
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let active_flags: Vec<bool> = match session.organize_plan.as_ref() {
                Some(plan) => plan.plans.iter().map(|p| p.is_active()).collect(),
                None => {
                    return Err(SfoError::InvalidConfig(
                        "belum ada rencana organizer".to_owned(),
                    ))
                }
            };
            for (slot, is_active) in session.organize_selected.iter_mut().zip(active_flags) {
                *slot = selected && is_active;
            }
        }
        self.get_organize_preview_slice(0, 200)
    }

    /// Menyiapkan ringkasan konfirmasi untuk aksi Organizer (T5.21).
    pub fn get_organize_confirmation(&self) -> Result<ConfirmationInfo> {
        let slice = self.get_organize_preview_slice(0, 1)?;
        let dst = {
            let session = self
                .state
                .session
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            session
                .organize_plan
                .as_ref()
                .map(|p| p.target_root.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        Ok(ConfirmationInfo::new(
            "organize",
            slice.selected_count,
            slice.selected_bytes,
            dst,
        ))
    }

    /// Menjalankan Dry-run atau Eksekusi nyata rencana Organizer yang dicentang (T5.9, T5.10, T5.21).
    pub fn execute_organize(
        &self,
        dry_run: bool,
        acknowledged_large_batch: bool,
        sink: Option<&Sender<UiEvent>>,
    ) -> Result<ExecutionSummaryDto> {
        let Some((sub_plan, entries)) = self.state.selected_organize_plan() else {
            return Err(SfoError::InvalidConfig(
                "belum ada rencana organizer yang siap dijalankan".to_owned(),
            ));
        };

        if !dry_run
            && !ConfirmationInfo::is_confirmed(sub_plan.plans.len(), acknowledged_large_batch)
        {
            return Err(SfoError::SafetyViolation(
                "eksekusi lebih dari 500 berkas memerlukan konfirmasi \"Saya mengerti\"".to_owned(),
            ));
        }

        let exec_cfg = ExecutionConfig::default()
            .with_dry_run(dry_run)
            .with_safety_policy(SafetyPolicy::default())
            .with_retry_policy(RetryPolicy::default());

        let summary = execute_organize_plan(
            &sub_plan,
            &entries,
            &exec_cfg,
            &self.state.history,
            &ScanControl::new(),
        )?;

        let dto = ExecutionSummaryDto::from(&summary);
        if let Some(out) = sink {
            let _ = out.send(UiEvent::ExecutionCompleted(dto.clone()));
        }
        Ok(dto)
    }

    /// Menjalankan Duplicate Finder pada hasil scan aktif (T5.11).
    pub fn run_dedup(
        &self,
        req: &DedupRequest,
        sink: Option<&Sender<UiEvent>>,
    ) -> Result<DuplicateSliceDto> {
        let entries = {
            let session = self
                .state
                .session
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let Some(scan_res) = session.scan_result.as_ref() else {
                return Err(SfoError::InvalidConfig(
                    "lakukan pemindaian folder terlebih dahulu".to_owned(),
                ));
            };
            scan_res.entries.clone()
        };

        let policy = build_master_policy(req);
        let dedup_cfg = DedupConfig::default()
            .with_match_mode(req.match_mode)
            .with_master_policy(policy);

        let cache_ref = self.state.hash_cache.as_deref();
        let result = find_duplicates(entries, &dedup_cfg, cache_ref, &ScanControl::new())?;
        let total_groups = result.groups.len();
        let total_reclaimable_bytes = result.total_reclaimable_bytes;

        self.state.set_dedup_result(result);

        if let Some(out) = sink {
            let _ = out.send(UiEvent::DuplicatesFound {
                total_groups,
                total_reclaimable_bytes,
            });
        }

        self.get_duplicate_groups_slice(0, 100)
    }

    /// Mengambil potongan grup duplikat untuk ditampilkan di UI.
    pub fn get_duplicate_groups_slice(
        &self,
        offset: usize,
        limit: usize,
    ) -> Result<DuplicateSliceDto> {
        self.state
            .get_duplicate_groups_slice(offset, limit)
            .ok_or_else(|| SfoError::InvalidConfig("belum ada hasil pencarian duplikat".to_owned()))
    }

    /// Memilih berkas master secara manual pada satu grup duplikat (T5.12).
    pub fn set_duplicate_master(
        &self,
        group_index: usize,
        file_index: usize,
    ) -> Result<DuplicateSliceDto> {
        {
            let mut session = self
                .state
                .session
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let (len, hardlinks) = {
                let Some(dedup) = session.dedup_result.as_mut() else {
                    return Err(SfoError::InvalidConfig(
                        "belum ada hasil pencarian duplikat".to_owned(),
                    ));
                };
                let Some(group) = dedup.groups.get_mut(group_index) else {
                    return Err(SfoError::InvalidConfig(
                        "grup duplikat tidak ditemukan".to_owned(),
                    ));
                };
                if file_index >= group.files.len() || group.hardlinks.contains(&file_index) {
                    return Err(SfoError::InvalidConfig(
                        "indeks berkas master tidak valid".to_owned(),
                    ));
                }
                group.master = file_index;
                (group.files.len(), group.hardlinks.clone())
            };
            for f_idx in 0..len {
                if f_idx == file_index || hardlinks.contains(&f_idx) {
                    session.dedup_trash_selected.remove(&(group_index, f_idx));
                } else {
                    session.dedup_trash_selected.insert((group_index, f_idx));
                }
            }
        }
        self.get_duplicate_groups_slice(0, 100)
    }

    /// Memilih master otomatis untuk semua grup berdasarkan kebijakan prioritas (T5.12, T6.4).
    pub fn auto_select_masters(&self, req: &DedupRequest) -> Result<DuplicateSliceDto> {
        let policy = build_master_policy(req);

        {
            let mut session = self
                .state
                .session
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let Some(mut dedup) = session.dedup_result.take() else {
                return Err(SfoError::InvalidConfig(
                    "belum ada hasil pencarian duplikat".to_owned(),
                ));
            };

            session.dedup_trash_selected.clear();
            for (g_idx, group) in dedup.groups.iter_mut().enumerate() {
                group.master = select_master(&group.files, &group.hardlinks, &policy);
                for f_idx in 0..group.files.len() {
                    if f_idx != group.master && !group.hardlinks.contains(&f_idx) {
                        session.dedup_trash_selected.insert((g_idx, f_idx));
                    }
                }
            }
            session.dedup_result = Some(dedup);
        }

        self.get_duplicate_groups_slice(0, 100)
    }

    /// Mengubah centang Trash untuk satu berkas duplikat (T5.14).
    pub fn toggle_duplicate_trash(
        &self,
        group_index: usize,
        file_index: usize,
        selected: bool,
    ) -> Result<DuplicateSliceDto> {
        {
            let mut session = self
                .state
                .session
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let allowed = {
                let Some(dedup) = session.dedup_result.as_ref() else {
                    return Err(SfoError::InvalidConfig(
                        "belum ada hasil pencarian duplikat".to_owned(),
                    ));
                };
                let Some(group) = dedup.groups.get(group_index) else {
                    return Err(SfoError::InvalidConfig(
                        "grup duplikat tidak ditemukan".to_owned(),
                    ));
                };
                file_index < group.files.len()
                    && file_index != group.master
                    && !group.hardlinks.contains(&file_index)
            };

            if allowed {
                if selected {
                    session
                        .dedup_trash_selected
                        .insert((group_index, file_index));
                } else {
                    session
                        .dedup_trash_selected
                        .remove(&(group_index, file_index));
                }
            }
        }
        self.get_duplicate_groups_slice(0, 100)
    }

    /// Menyiapkan ringkasan konfirmasi untuk aksi Trash duplikat (T5.21).
    pub fn get_dedup_confirmation(&self) -> Result<ConfirmationInfo> {
        let slice = self.get_duplicate_groups_slice(0, 1)?;
        Ok(ConfirmationInfo::new(
            "trash_duplicates",
            slice.selected_trash_count,
            slice.selected_trash_bytes,
            "Recycle Bin / Trash",
        ))
    }

    /// Memindahkan berkas duplikat yang dicentang ke Recycle Bin / Trash (T5.14, T5.21).
    pub fn execute_dedup_trash(
        &self,
        dry_run: bool,
        acknowledged_large_batch: bool,
        sink: Option<&Sender<UiEvent>>,
    ) -> Result<ExecutionSummaryDto> {
        let targets = self.state.selected_trash_entries();
        if targets.is_empty() {
            return Err(SfoError::InvalidConfig(
                "tidak ada berkas duplikat yang dicentang untuk dipindah ke Trash".to_owned(),
            ));
        }

        if !dry_run && !ConfirmationInfo::is_confirmed(targets.len(), acknowledged_large_batch) {
            return Err(SfoError::SafetyViolation(
                "penghapusan lebih dari 500 berkas memerlukan konfirmasi \"Saya mengerti\""
                    .to_owned(),
            ));
        }

        let exec_cfg = ExecutionConfig::default()
            .with_dry_run(dry_run)
            .with_safety_policy(SafetyPolicy::default())
            .with_retry_policy(RetryPolicy::default());

        let summary = execute_dedup_trash(
            &targets,
            &exec_cfg,
            &self.state.history,
            &ScanControl::new(),
        )?;

        let dto = ExecutionSummaryDto::from(&summary);
        if let Some(out) = sink {
            let _ = out.send(UiEvent::ExecutionCompleted(dto.clone()));
        }
        Ok(dto)
    }

    /// Mengganti berkas duplikat yang dicentang dengan hardlink menuju master setelah verifikasi hash penuh
    /// dan konfirmasi peringatan terpisah (T4.16, T5.15).
    pub fn execute_dedup_hardlink(
        &self,
        dry_run: bool,
        confirmed_hardlink_warning: bool,
        sink: Option<&Sender<UiEvent>>,
    ) -> Result<ExecutionSummaryDto> {
        let replacements = self.state.selected_hardlink_replacements();
        if replacements.is_empty() {
            return Err(SfoError::InvalidConfig(
                "tidak ada berkas duplikat yang dicentang untuk diganti dengan hardlink".to_owned(),
            ));
        }

        let exec_cfg = ExecutionConfig::default()
            .with_dry_run(dry_run)
            .with_safety_policy(SafetyPolicy::default())
            .with_retry_policy(RetryPolicy::default());

        let summary = execute_dedup_hardlink(
            &replacements,
            confirmed_hardlink_warning,
            &exec_cfg,
            &self.state.history,
            &ScanControl::new(),
        )?;

        let dto = ExecutionSummaryDto::from(&summary);
        if let Some(out) = sink {
            let _ = out.send(UiEvent::ExecutionCompleted(dto.clone()));
        }
        Ok(dto)
    }

    /// Mencari grup gambar mirip menggunakan perceptual hash (pHash) pada hasil scan aktif (T2.11).
    pub fn find_similar_images(
        &self,
        max_distance: u32,
        req: &DedupRequest,
    ) -> Result<Vec<SimilarGroupDto>> {
        let entries = {
            let session = self
                .state
                .session
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let Some(scan_res) = session.scan_result.as_ref() else {
                return Err(SfoError::InvalidConfig(
                    "lakukan pemindaian folder terlebih dahulu".to_owned(),
                ));
            };
            scan_res.entries.clone()
        };

        let policy = build_master_policy(req);
        let groups = find_similar_images(&entries, max_distance, &policy, None)?;
        Ok(groups
            .into_iter()
            .map(|g| SimilarGroupDto {
                representative_phash: format!("{:016x}", g.representative_phash),
                files: g
                    .files
                    .into_iter()
                    .enumerate()
                    .map(|(idx, f)| SimilarFileDto {
                        path: f.path.to_string_lossy().into_owned(),
                        size: f.size,
                        distance: g.distances.get(idx).copied().unwrap_or(0),
                        is_master: idx == g.master,
                    })
                    .collect(),
            })
            .collect())
    }

    /// Mengambil daftar batch riwayat (T5.18).
    pub fn list_history_batches(&self) -> Result<Vec<BatchDto>> {
        let batches = self.state.history.list_batches()?;
        Ok(batches.into_iter().map(BatchDto::from).collect())
    }

    /// Mengambil detail seluruh operasi untuk satu batch (T5.19).
    pub fn get_batch_detail(&self, batch_id: i64) -> Result<Vec<OperationDto>> {
        let ops = self.state.history.get_batch_operations(batch_id)?;
        Ok(ops.into_iter().map(OperationDto::from).collect())
    }

    /// Menjalankan undo per batch (T5.19).
    pub fn undo_batch(
        &self,
        batch_id: i64,
        sink: Option<&Sender<UiEvent>>,
    ) -> Result<UndoSummaryDto> {
        let summary = undo_batch(
            &self.state.history,
            batch_id,
            &SafetyPolicy::default(),
            &RetryPolicy::default(),
        )?;
        let dto = UndoSummaryDto::from(summary);
        if let Some(out) = sink {
            let _ = out.send(UiEvent::UndoCompleted(dto.clone()));
        }
        Ok(dto)
    }

    /// Mengambil daftar operasi `Pending` untuk pemeriksaan setelah crash (T5.20).
    pub fn get_pending_operations(&self) -> Result<Vec<OperationDto>> {
        let ops = self.state.history.find_pending_operations()?;
        Ok(ops.into_iter().map(OperationDto::from).collect())
    }

    /// Menghapus seluruh riwayat batch dan operasi dari Pengaturan (T5.25).
    pub fn clear_history(&self) -> Result<()> {
        self.state.history.clear_history()
    }

    /// Mengembalikan daftar blacklist folder sistem secara read-only (T5.24).
    pub fn get_system_blacklist(&self) -> Vec<String> {
        self.state
            .blacklist
            .system_paths()
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect()
    }

    /// Mengambil pengaturan aplikasi saat ini (T5.22, T5.23).
    pub fn get_settings(&self) -> AppSettings {
        self.state
            .settings
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Memperbarui pengaturan tema, bahasa, dan filter default (T5.22, T5.23).
    pub fn update_settings(&self, updated: AppSettings) -> AppSettings {
        let mut guard = self
            .state
            .settings
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = updated;
        guard.clone()
    }

    /// Mengekspor laporan scan, organizer, atau duplikat sebagai string CSV/JSON (T5.26, T6.1).
    pub fn export_report(&self, kind: ReportKind, format: ReportFormat) -> Result<String> {
        let session = self
            .state
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match kind {
            ReportKind::Scan => {
                let Some(scan_res) = session.scan_result.as_ref() else {
                    return Err(SfoError::InvalidConfig(
                        "belum ada hasil pemindaian untuk diekspor".to_owned(),
                    ));
                };
                export_scan_report(scan_res, format)
            }
            ReportKind::Organize => {
                let Some(plan) = session.organize_plan.as_ref() else {
                    return Err(SfoError::InvalidConfig(
                        "belum ada rencana organizer untuk diekspor".to_owned(),
                    ));
                };
                export_organize_report(plan, format)
            }
            ReportKind::Duplicates => {
                let Some(dedup) = session.dedup_result.as_ref() else {
                    return Err(SfoError::InvalidConfig(
                        "belum ada hasil duplikat untuk diekspor".to_owned(),
                    ));
                };
                export_dedup_report(dedup, format)
            }
        }
    }

    /// Mengekspor laporan langsung ke path berkas yang dipilih pengguna (T5.26, T6.1).
    pub fn export_report_to_file(
        &self,
        kind: ReportKind,
        format: ReportFormat,
        output_path: &str,
    ) -> Result<()> {
        let content = self.export_report(kind, format)?;
        write_report_file(PathBuf::from(output_path.trim()).as_path(), &content)
    }

    /// Menyimpan profile aturan organizer ke SQLite (T6.2, T3.11).
    pub fn save_profile(&self, name: &str, req: &OrganizeRequest) -> Result<i64> {
        let rules = build_organizer_rules(req);
        self.state.history.save_profile(name, &rules)
    }

    /// Memuat satu profile aturan organizer berdasarkan nama (T6.2).
    pub fn load_profile(&self, name: &str) -> Result<OrganizerProfile> {
        self.state.history.load_profile(name)
    }

    /// Mengambil daftar seluruh profile tersimpan (T6.2).
    pub fn list_profiles(&self) -> Result<Vec<ProfileSummary>> {
        self.state.history.list_profiles()
    }

    /// Mengganti nama profile yang sudah ada (T6.2).
    pub fn rename_profile(&self, old_name: &str, new_name: &str) -> Result<()> {
        self.state.history.rename_profile(old_name, new_name)
    }

    /// Menghapus profile berdasarkan nama (T6.2).
    pub fn delete_profile(&self, name: &str) -> Result<bool> {
        self.state.history.delete_profile(name)
    }

    /// Mengekspor satu profile tersimpan menjadi JSON (T6.3).
    pub fn export_profile(&self, name: &str) -> Result<String> {
        let profile = self.state.history.load_profile(name)?;
        export_profile_json(&profile)
    }

    /// Mengimpor profile dari string JSON dan menyimpannya ke SQLite (T6.3).
    pub fn import_profile(&self, json_str: &str) -> Result<OrganizerProfile> {
        let profile = import_profile_json(json_str)?;
        self.state
            .history
            .save_profile(&profile.name, &profile.rules)?;
        self.state.history.load_profile(&profile.name)
    }
}

fn build_organizer_rules(req: &OrganizeRequest) -> OrganizerRules {
    let mut rules = OrganizerRules::default()
        .with_by_category(req.by_category)
        .with_by_date(req.by_date)
        .with_date_source(req.date_source)
        .with_date_format(req.date_format)
        .with_categories(CategoryMap::default())
        .with_regex_rules(req.regex_rules.clone());
    if let Some(tmpl) = req.custom_template.as_deref().map(str::trim) {
        if !tmpl.is_empty() {
            rules = rules.with_custom_template(tmpl);
        }
    }
    rules
}

fn build_master_policy(req: &DedupRequest) -> MasterPolicy {
    let priority_folders = req
        .priority_folders
        .iter()
        .map(|p| PathBuf::from(p.trim()))
        .filter(|p| !p.as_os_str().is_empty())
        .collect();
    let deprioritized_folders = req
        .deprioritized_folders
        .iter()
        .map(|p| PathBuf::from(p.trim()))
        .filter(|p| !p.as_os_str().is_empty())
        .collect();

    MasterPolicy::default()
        .with_priority_folders(priority_folders)
        .with_deprioritized_folders(deprioritized_folders)
        .with_use_created_time(req.use_created_time)
        .with_preferred_name_patterns(req.preferred_name_patterns.clone())
        .with_avoid_name_patterns(req.avoid_name_patterns.clone())
        .with_prefer_shorter_path(req.prefer_shorter_path)
}

fn build_scan_config(req: &ScanRequest) -> ScanConfig {
    let roots = req
        .roots
        .iter()
        .map(|s| PathBuf::from(s.trim()))
        .filter(|p| !p.as_os_str().is_empty())
        .collect();

    let filter = ScanFilter::default()
        .with_min_size(req.min_size)
        .with_exclude_patterns(req.exclude_patterns.clone())
        .with_extensions(req.extensions.clone())
        .with_include_subfolders(req.include_subfolders)
        .with_follow_symlinks(req.follow_symlinks);

    ScanConfig::new(roots).with_filter(filter)
}
