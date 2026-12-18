//! Manajemen state aplikasi GUI dan DTO serializable untuk jembatan UI ↔ core.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use sfo_core::{
    BatchKind, BatchRecord, DedupResult, DryRunSummary, DuplicateGroup, ExecutionSummary,
    FileEntry, HardlinkReplacement, HashCache, HistoryStore, ItemOutcome, OpKind, OpStatus,
    OperationLog, OrganizePlan, ScanControl, ScanProgress, ScanResult, ScanSummary, StorageWarning,
    SystemBlacklist, UndoSummary, DEFAULT_MIN_SIZE_BYTES,
};

/// Batas jumlah berkas yang mewajibkan centang "Saya mengerti" pada dialog konfirmasi (T5.21).
pub const DESTRUCTIVE_ACK_THRESHOLD: usize = 500;

/// Pilihan tema antarmuka (T5.22).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
}

/// Pilihan bahasa antarmuka (T5.23).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Id,
    En,
}

/// Pengaturan aplikasi yang dapat diubah dari tab Pengaturan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub theme: ThemeMode,
    pub language: Language,
    pub default_min_size: u64,
    pub default_exclude_patterns: Vec<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Light,
            language: Language::Id,
            default_min_size: DEFAULT_MIN_SIZE_BYTES,
            default_exclude_patterns: vec!["node_modules".to_owned(), ".git".to_owned()],
        }
    }
}

/// Satu baris preview Organizer untuk tabel tervirtualisasi (T5.8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewRowDto {
    pub index: usize,
    pub selected: bool,
    pub from: String,
    pub to: String,
    pub rule_id: String,
    pub conflict_resolved: bool,
    pub skip_reason: Option<String>,
    pub size: u64,
}

/// Potongan (slice) data preview untuk rendering 100.000 baris secara efisien.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewSliceDto {
    pub total: usize,
    pub offset: usize,
    pub rows: Vec<PreviewRowDto>,
    pub summary: DryRunSummary,
    pub selected_count: usize,
    pub selected_bytes: u64,
}

/// Representasi berkas di dalam satu grup duplikat (T5.11–T5.13).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateFileDto {
    pub file_index: usize,
    pub path: String,
    pub size: u64,
    pub modified_unix: i64,
    pub is_master: bool,
    pub is_hardlink: bool,
    pub selected_for_trash: bool,
}

/// Satu grup duplikat untuk ditampilkan di UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroupDto {
    pub group_index: usize,
    pub hash_hex: String,
    pub size: u64,
    pub reclaimable_bytes: u64,
    pub files: Vec<DuplicateFileDto>,
}

/// Potongan daftar grup duplikat untuk pagination/virtualisasi.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateSliceDto {
    pub total_groups: usize,
    pub offset: usize,
    pub groups: Vec<DuplicateGroupDto>,
    pub total_reclaimable_bytes: u64,
    pub selected_trash_count: usize,
    pub selected_trash_bytes: u64,
}

/// Berkas gambar mirip hasil perceptual hash (T2.11).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimilarFileDto {
    pub path: String,
    pub size: u64,
    pub distance: u32,
    pub is_master: bool,
}

/// Satu grup gambar mirip berdasarkan pHash.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimilarGroupDto {
    pub representative_phash: String,
    pub files: Vec<SimilarFileDto>,
}

/// Ringkasan eksekusi yang siap ditampilkan di UI (T5.10).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionRecordDto {
    pub from: String,
    pub to: Option<String>,
    pub status: String,
    pub reason: Option<String>,
    pub warnings: Vec<String>,
}

/// Ringkasan batch eksekusi untuk UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionSummaryDto {
    pub batch_id: Option<i64>,
    pub dry_run: bool,
    pub total: usize,
    pub succeeded: usize,
    pub skipped: usize,
    pub needs_rescan: usize,
    pub failed: usize,
    pub cancelled: bool,
    pub storage_warnings: Vec<StorageWarning>,
    pub records: Vec<ExecutionRecordDto>,
}

impl From<&ExecutionSummary> for ExecutionSummaryDto {
    fn from(s: &ExecutionSummary) -> Self {
        let records = s
            .records
            .iter()
            .map(|r| {
                let (status, reason) = match &r.outcome {
                    ItemOutcome::Succeeded => ("succeeded".to_owned(), None),
                    ItemOutcome::DryRunPlanned => ("dry_run_planned".to_owned(), None),
                    ItemOutcome::Skipped { reason } => ("skipped".to_owned(), Some(reason.clone())),
                    ItemOutcome::NeedsRescan => (
                        "needs_rescan".to_owned(),
                        Some("berkas berubah sejak scan; perlu scan ulang".to_owned()),
                    ),
                    ItemOutcome::Failed { reason } => ("failed".to_owned(), Some(reason.clone())),
                };
                ExecutionRecordDto {
                    from: r.from.to_string_lossy().into_owned(),
                    to: r.to.as_ref().map(|p| p.to_string_lossy().into_owned()),
                    status,
                    reason,
                    warnings: r.warnings.clone(),
                }
            })
            .collect();

        Self {
            batch_id: s.batch_id,
            dry_run: s.dry_run,
            total: s.total,
            succeeded: s.succeeded,
            skipped: s.skipped,
            needs_rescan: s.needs_rescan,
            failed: s.failed,
            cancelled: s.cancelled,
            storage_warnings: s.storage_warnings.clone(),
            records,
        }
    }
}

/// DTO riwayat batch untuk Tab Riwayat (T5.18).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchDto {
    pub id: i64,
    pub created_at: i64,
    pub kind: BatchKind,
    pub summary: Option<String>,
}

impl From<BatchRecord> for BatchDto {
    fn from(b: BatchRecord) -> Self {
        Self {
            id: b.id,
            created_at: b.created_at,
            kind: b.kind,
            summary: b.summary,
        }
    }
}

/// DTO satu operasi di dalam detail batch atau pemulihan `Pending` (T5.19, T5.20).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationDto {
    pub id: i64,
    pub batch_id: i64,
    pub timestamp: i64,
    pub op: OpKind,
    pub from: String,
    pub to: Option<String>,
    pub status: OpStatus,
    pub error: Option<String>,
}

impl From<OperationLog> for OperationDto {
    fn from(op: OperationLog) -> Self {
        Self {
            id: op.id,
            batch_id: op.batch_id,
            timestamp: op.timestamp,
            op: op.op,
            from: op.from.to_string_lossy().into_owned(),
            to: op.to.map(|p| p.to_string_lossy().into_owned()),
            status: op.status,
            error: op.error,
        }
    }
}

/// DTO kegagalan undo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UndoFailureDto {
    pub operation_id: i64,
    pub path: String,
    pub reason: String,
}

/// Ringkasan hasil undo batch untuk UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UndoSummaryDto {
    pub batch_id: i64,
    pub total_candidates: usize,
    pub undone: usize,
    pub skipped: usize,
    pub failed: usize,
    pub failures: Vec<UndoFailureDto>,
}

impl From<UndoSummary> for UndoSummaryDto {
    fn from(u: UndoSummary) -> Self {
        Self {
            batch_id: u.batch_id,
            total_candidates: u.total_candidates,
            undone: u.undone,
            skipped: u.skipped,
            failed: u.failed,
            failures: u
                .failures
                .into_iter()
                .map(|f| UndoFailureDto {
                    operation_id: f.operation_id,
                    path: f.path.to_string_lossy().into_owned(),
                    reason: f.reason,
                })
                .collect(),
        }
    }
}

/// Status konfirmasi aksi destruktif (T5.21).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfirmationInfo {
    pub action: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub destination: String,
    pub requires_ack: bool,
}

impl ConfirmationInfo {
    pub fn new(
        action: impl Into<String>,
        file_count: usize,
        total_bytes: u64,
        destination: impl Into<String>,
    ) -> Self {
        Self {
            action: action.into(),
            file_count,
            total_bytes,
            destination: destination.into(),
            requires_ack: file_count > DESTRUCTIVE_ACK_THRESHOLD,
        }
    }

    /// Memeriksa apakah eksekusi diizinkan sesuai batas 500 file.
    pub fn is_confirmed(file_count: usize, acknowledged: bool) -> bool {
        file_count <= DESTRUCTIVE_ACK_THRESHOLD || acknowledged
    }
}

/// Event yang dikirim dari core ke UI (T5.3).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum UiEvent {
    ScanWarning(StorageWarning),
    ScanProgress(ScanProgress),
    ScanFinished(ScanSummary),
    CancelPending {
        message: String,
    },
    OrganizePlanned {
        summary: DryRunSummary,
        total_rows: usize,
    },
    DuplicatesFound {
        total_groups: usize,
        total_reclaimable_bytes: u64,
    },
    ExecutionCompleted(ExecutionSummaryDto),
    UndoCompleted(UndoSummaryDto),
    Error {
        message: String,
    },
}

/// Data aktif sesi pemindaian, organizer, dan duplicates di memori.
#[derive(Default)]
pub struct ActiveSession {
    pub scan_result: Option<ScanResult>,
    pub organize_plan: Option<OrganizePlan>,
    pub organize_selected: Vec<bool>,
    pub dedup_result: Option<DedupResult>,
    /// Set pasangan `(group_index, file_index)` yang dicentang untuk dipindah ke Trash.
    pub dedup_trash_selected: HashSet<(usize, usize)>,
    pub active_control: Option<ScanControl>,
    pub is_busy: bool,
}

/// State global aplikasi yang dipakai bersama oleh `AppBridge` dan command Tauri.
pub struct AppState {
    pub session: Mutex<ActiveSession>,
    pub settings: Mutex<AppSettings>,
    pub history: Arc<HistoryStore>,
    pub hash_cache: Option<Arc<HashCache>>,
    pub blacklist: SystemBlacklist,
}

impl AppState {
    /// Membuat `AppState` dengan penyimpanan SQLite di `data_dir` (atau in-memory untuk test).
    pub fn new(history: HistoryStore, hash_cache: Option<HashCache>) -> Self {
        Self {
            session: Mutex::new(ActiveSession::default()),
            settings: Mutex::new(AppSettings::default()),
            history: Arc::new(history),
            hash_cache: hash_cache.map(Arc::new),
            blacklist: SystemBlacklist::default(),
        }
    }

    /// Membuka penyimpanan persisten di direktori data aplikasi OS.
    pub fn open_in_dir(data_dir: &std::path::Path) -> sfo_core::Result<Self> {
        std::fs::create_dir_all(data_dir)?;
        let history_path = data_dir.join("sfo_history.db");
        let cache_path = data_dir.join("sfo_hash_cache.db");
        let history = HistoryStore::open(&history_path)?;
        let hash_cache = HashCache::open(&cache_path)?;
        Ok(Self::new(history, Some(hash_cache)))
    }

    /// Mengisi status centang default untuk tabel preview Organizer.
    pub fn set_organize_plan(&self, plan: OrganizePlan) {
        let mut session = self
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let selected = plan.plans.iter().map(|p| p.is_active()).collect();
        session.organize_selected = selected;
        session.organize_plan = Some(plan);
    }

    /// Mengisi hasil Duplicate Finder dan mencentang seluruh salinan non-master & non-hardlink.
    pub fn set_dedup_result(&self, result: DedupResult) {
        let mut session = self
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut selected = HashSet::new();
        for (g_idx, group) in result.groups.iter().enumerate() {
            for (f_idx, _) in group.files.iter().enumerate() {
                if f_idx != group.master && !group.hardlinks.contains(&f_idx) {
                    selected.insert((g_idx, f_idx));
                }
            }
        }
        session.dedup_trash_selected = selected;
        session.dedup_result = Some(result);
    }

    /// Mengambil potongan baris preview Organizer untuk virtual scrolling (mendukung 100.000+ baris).
    pub fn get_organize_preview_slice(
        &self,
        offset: usize,
        limit: usize,
    ) -> Option<PreviewSliceDto> {
        let session = self
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let plan = session.organize_plan.as_ref()?;
        let entries = session
            .scan_result
            .as_ref()
            .map(|r| r.entries.as_slice())
            .unwrap_or(&[]);

        let size_by_path: std::collections::HashMap<&PathBuf, u64> =
            entries.iter().map(|e| (&e.path, e.size)).collect();

        let mut selected_count = 0usize;
        let mut selected_bytes = 0u64;
        for (idx, item) in plan.plans.iter().enumerate() {
            if item.is_active() && session.organize_selected.get(idx).copied().unwrap_or(false) {
                selected_count += 1;
                selected_bytes = selected_bytes
                    .saturating_add(size_by_path.get(&item.from).copied().unwrap_or(0));
            }
        }

        let total = plan.plans.len();
        let start = offset.min(total);
        let end = start.saturating_add(limit).min(total);

        let rows = (start..end)
            .map(|idx| {
                let item = &plan.plans[idx];
                PreviewRowDto {
                    index: idx,
                    selected: session.organize_selected.get(idx).copied().unwrap_or(false),
                    from: item.from.to_string_lossy().into_owned(),
                    to: item.to.to_string_lossy().into_owned(),
                    rule_id: item.rule_id.clone(),
                    conflict_resolved: item.conflict_resolved,
                    skip_reason: item.skip_reason.as_ref().map(|r| format!("{r:?}")),
                    size: size_by_path.get(&item.from).copied().unwrap_or(0),
                }
            })
            .collect();

        Some(PreviewSliceDto {
            total,
            offset: start,
            rows,
            summary: plan.summary.clone(),
            selected_count,
            selected_bytes,
        })
    }

    /// Mengambil potongan grup duplikat untuk pagination/virtual scrolling.
    pub fn get_duplicate_groups_slice(
        &self,
        offset: usize,
        limit: usize,
    ) -> Option<DuplicateSliceDto> {
        let session = self
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let dedup = session.dedup_result.as_ref()?;

        let mut selected_trash_count = 0usize;
        let mut selected_trash_bytes = 0u64;
        for &(g_idx, f_idx) in &session.dedup_trash_selected {
            if let Some(group) = dedup.groups.get(g_idx) {
                if let Some(file) = group.files.get(f_idx) {
                    if f_idx != group.master && !group.hardlinks.contains(&f_idx) {
                        selected_trash_count += 1;
                        selected_trash_bytes = selected_trash_bytes.saturating_add(file.size);
                    }
                }
            }
        }

        let total_groups = dedup.groups.len();
        let start = offset.min(total_groups);
        let end = start.saturating_add(limit).min(total_groups);

        let groups = (start..end)
            .map(|g_idx| group_to_dto(g_idx, &dedup.groups[g_idx], &session.dedup_trash_selected))
            .collect();

        Some(DuplicateSliceDto {
            total_groups,
            offset: start,
            groups,
            total_reclaimable_bytes: dedup.total_reclaimable_bytes,
            selected_trash_count,
            selected_trash_bytes,
        })
    }

    /// Mengumpulkan daftar `FileEntry` yang dicentang pada tab Organizer dan membangun sub-plan.
    pub fn selected_organize_plan(&self) -> Option<(OrganizePlan, Vec<FileEntry>)> {
        let session = self
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let plan = session.organize_plan.as_ref()?;
        let entries = session.scan_result.as_ref()?.entries.clone();

        let filtered_plans: Vec<_> = plan
            .plans
            .iter()
            .enumerate()
            .filter(|(idx, item)| {
                item.is_active()
                    && session
                        .organize_selected
                        .get(*idx)
                        .copied()
                        .unwrap_or(false)
            })
            .map(|(_, item)| item.clone())
            .collect();

        let planned_moves = filtered_plans.len();
        let conflicts_resolved = filtered_plans
            .iter()
            .filter(|p| p.conflict_resolved)
            .count();

        let sub_plan = OrganizePlan {
            target_root: plan.target_root.clone(),
            plans: filtered_plans,
            summary: DryRunSummary {
                total: planned_moves,
                planned_moves,
                conflicts_resolved,
                skipped: 0,
            },
        };

        Some((sub_plan, entries))
    }

    /// Mengumpulkan daftar `FileEntry` duplikat yang dicentang untuk dipindah ke Trash.
    pub fn selected_trash_entries(&self) -> Vec<FileEntry> {
        let session = self
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(dedup) = session.dedup_result.as_ref() else {
            return Vec::new();
        };

        let mut targets = Vec::new();
        for (g_idx, group) in dedup.groups.iter().enumerate() {
            for (f_idx, entry) in group.files.iter().enumerate() {
                if f_idx != group.master
                    && !group.hardlinks.contains(&f_idx)
                    && session.dedup_trash_selected.contains(&(g_idx, f_idx))
                {
                    targets.push(entry.clone());
                }
            }
        }
        targets
    }

    /// Mengumpulkan pasangan `(master, duplicate, hash)` yang dicentang untuk diganti hardlink (T4.16, T5.15).
    pub fn selected_hardlink_replacements(&self) -> Vec<HardlinkReplacement> {
        let session = self
            .session
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(dedup) = session.dedup_result.as_ref() else {
            return Vec::new();
        };

        let mut replacements = Vec::new();
        for (g_idx, group) in dedup.groups.iter().enumerate() {
            let Some(master) = group.files.get(group.master) else {
                continue;
            };
            for (f_idx, entry) in group.files.iter().enumerate() {
                if f_idx != group.master
                    && !group.hardlinks.contains(&f_idx)
                    && session.dedup_trash_selected.contains(&(g_idx, f_idx))
                {
                    replacements.push(HardlinkReplacement {
                        master: master.clone(),
                        duplicate: entry.clone(),
                        expected_hash: group.hash,
                    });
                }
            }
        }
        replacements
    }
}

fn group_to_dto(
    group_index: usize,
    group: &DuplicateGroup,
    trash_selected: &HashSet<(usize, usize)>,
) -> DuplicateGroupDto {
    let files = group
        .files
        .iter()
        .enumerate()
        .map(|(f_idx, entry)| {
            let is_master = f_idx == group.master;
            let is_hardlink = group.hardlinks.contains(&f_idx);
            let selected_for_trash =
                !is_master && !is_hardlink && trash_selected.contains(&(group_index, f_idx));
            let modified_unix = entry
                .modified
                .duration_since(UNIX_EPOCH)
                .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
                .unwrap_or(0);

            DuplicateFileDto {
                file_index: f_idx,
                path: entry.path.to_string_lossy().into_owned(),
                size: entry.size,
                modified_unix,
                is_master,
                is_hardlink,
                selected_for_trash,
            }
        })
        .collect();

    DuplicateGroupDto {
        group_index,
        hash_hex: encode_hex(&group.hash),
        size: group.size,
        reclaimable_bytes: group.reclaimable_bytes(),
        files,
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
