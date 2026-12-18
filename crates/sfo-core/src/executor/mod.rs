//! Modul eksekutor operasi berkas (`executor`) yang aman dan best-effort (Epik 4B).
//!
//! Fitur utama:
//! - Move dengan `rename` dan fallback copy-verify-delete lintas volume (T4.8–T4.11)
//! - Hapus default ke Recycle Bin / Trash via `trash` (T4.12)
//! - Retry otomatis pada file terkunci di Windows: 3x jeda 200 ms (T4.13)
//! - Best-effort per file: satu kegagalan tidak membatalkan batch (T4.14)
//! - `remove_file` hanya untuk berkas sementara `.sfo-tmp` milik aplikasi (T4.17)

pub mod hardlink_op;
pub mod move_op;
pub mod retry;
pub mod trash_op;
pub mod verify;

use std::collections::HashMap;
use std::path::PathBuf;

use crate::error::{Result, SfoError};
use crate::history::{BatchKind, HistoryStore, OpKind};
use crate::logging::RedactedPath;
use crate::model::FileEntry;
use crate::organizer::OrganizePlan;
use crate::safety::{
    validate_move_operation, validate_trash_operation, SafetyPolicy, StorageWarning,
};
use crate::scanner::{ControlState, ScanControl};

pub use hardlink_op::{replace_duplicate_with_hardlink, HardlinkReplacement};
pub use move_op::{move_file, MoveOutcome};
pub use retry::{RetryPolicy, DEFAULT_RETRY_ATTEMPTS, DEFAULT_RETRY_DELAY};
pub use trash_op::move_to_trash;
pub use verify::{cleanup_tmp_file, copy_verify_replace, is_sfo_tmp_file, SFO_TMP_SUFFIX};

/// Konfigurasi eksekusi batch.
#[derive(Debug, Clone)]
pub struct ExecutionConfig {
    /// Jika `true`, hanya melakukan validasi safety tanpa mengubah sistem berkas (aman secara default).
    pub dry_run: bool,
    /// Kebijakan retry untuk file terkunci.
    pub retry_policy: RetryPolicy,
    /// Kebijakan keamanan (blacklist, symlink, traversal, izin tulis, mtime/size).
    pub safety_policy: SafetyPolicy,
}

impl Default for ExecutionConfig {
    fn default() -> Self {
        Self {
            dry_run: true,
            retry_policy: RetryPolicy::default(),
            safety_policy: SafetyPolicy::default(),
        }
    }
}

impl ExecutionConfig {
    /// Mengaktifkan atau menonaktifkan mode dry-run.
    pub fn with_dry_run(mut self, dry_run: bool) -> Self {
        self.dry_run = dry_run;
        self
    }

    /// Menetapkan kebijakan retry khusus.
    pub fn with_retry_policy(mut self, retry_policy: RetryPolicy) -> Self {
        self.retry_policy = retry_policy;
        self
    }

    /// Menetapkan kebijakan keamanan khusus.
    pub fn with_safety_policy(mut self, safety_policy: SafetyPolicy) -> Self {
        self.safety_policy = safety_policy;
        self
    }
}

/// Hasil eksekusi untuk satu berkas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemOutcome {
    /// Operasi berhasil dijalankan.
    Succeeded,
    /// Mode dry-run: lolos validasi safety dan siap dieksekusi.
    DryRunPlanned,
    /// Dilewati sesuai rencana (misal sudah berada di tempat).
    Skipped { reason: String },
    /// Berkas berubah atau hilang sejak scan sehingga perlu scan ulang (T4.6).
    NeedsRescan,
    /// Operasi gagal dijalankan (dengan pesan penyebab).
    Failed { reason: String },
}

/// Rincian hasil satu operasi dalam batch eksekusi.
#[derive(Debug, Clone)]
pub struct ExecutionRecord {
    pub from: PathBuf,
    pub to: Option<PathBuf>,
    pub outcome: ItemOutcome,
    pub warnings: Vec<String>,
}

/// Ringkasan lengkap satu batch eksekusi.
#[derive(Debug, Clone)]
pub struct ExecutionSummary {
    pub batch_id: Option<i64>,
    pub dry_run: bool,
    pub total: usize,
    pub succeeded: usize,
    pub skipped: usize,
    pub needs_rescan: usize,
    pub failed: usize,
    pub cancelled: bool,
    pub storage_warnings: Vec<StorageWarning>,
    pub records: Vec<ExecutionRecord>,
}

/// Mengeksekusi `OrganizePlan` secara best-effort per berkas dengan validasi safety & catatan SQLite.
pub fn execute_organize_plan(
    plan: &OrganizePlan,
    entries: &[FileEntry],
    config: &ExecutionConfig,
    history: &HistoryStore,
    control: &ScanControl,
) -> Result<ExecutionSummary> {
    let entry_map: HashMap<&PathBuf, &FileEntry> = entries.iter().map(|e| (&e.path, e)).collect();

    let batch_id = if config.dry_run {
        None
    } else {
        Some(history.begin_batch(BatchKind::Organize)?)
    };

    let mut summary = ExecutionSummary {
        batch_id,
        dry_run: config.dry_run,
        total: plan.plans.len(),
        succeeded: 0,
        skipped: 0,
        needs_rescan: 0,
        failed: 0,
        cancelled: false,
        storage_warnings: Vec::new(),
        records: Vec::with_capacity(plan.plans.len()),
    };

    for item in &plan.plans {
        if control.check() == ControlState::Cancelled {
            summary.cancelled = true;
            break;
        }

        if let Some(skip_reason) = &item.skip_reason {
            summary.skipped += 1;
            summary.records.push(ExecutionRecord {
                from: item.from.clone(),
                to: Some(item.to.clone()),
                outcome: ItemOutcome::Skipped {
                    reason: format!("{skip_reason:?}"),
                },
                warnings: Vec::new(),
            });
            continue;
        }

        let Some(&entry) = entry_map.get(&item.from) else {
            summary.needs_rescan += 1;
            summary.records.push(ExecutionRecord {
                from: item.from.clone(),
                to: Some(item.to.clone()),
                outcome: ItemOutcome::NeedsRescan,
                warnings: vec!["metadata hasil scan tidak ditemukan; perlu scan ulang".to_owned()],
            });
            continue;
        };

        let storage_warns = match validate_move_operation(
            &config.safety_policy,
            entry,
            &item.to,
            Some(&plan.target_root),
        ) {
            Ok(warns) => warns,
            Err(SfoError::NeedsRescan) => {
                summary.needs_rescan += 1;
                summary.records.push(ExecutionRecord {
                    from: item.from.clone(),
                    to: Some(item.to.clone()),
                    outcome: ItemOutcome::NeedsRescan,
                    warnings: vec![
                        "ukuran atau mtime berubah sejak scan; perlu scan ulang".to_owned()
                    ],
                });
                continue;
            }
            Err(err) => {
                summary.failed += 1;
                summary.records.push(ExecutionRecord {
                    from: item.from.clone(),
                    to: Some(item.to.clone()),
                    outcome: ItemOutcome::Failed {
                        reason: err.to_string(),
                    },
                    warnings: Vec::new(),
                });
                continue;
            }
        };

        summary.storage_warnings.extend(storage_warns);

        if config.dry_run {
            summary.records.push(ExecutionRecord {
                from: item.from.clone(),
                to: Some(item.to.clone()),
                outcome: ItemOutcome::DryRunPlanned,
                warnings: Vec::new(),
            });
            continue;
        }

        let Some(active_batch_id) = batch_id else {
            continue;
        };
        let op_id =
            history.record_pending_op(active_batch_id, OpKind::Move, &item.from, Some(&item.to))?;

        match move_file(&item.from, &item.to, &config.retry_policy) {
            Ok(move_outcome) => {
                history.mark_op_done(op_id)?;
                summary.succeeded += 1;
                summary.records.push(ExecutionRecord {
                    from: item.from.clone(),
                    to: Some(item.to.clone()),
                    outcome: ItemOutcome::Succeeded,
                    warnings: move_outcome.warnings,
                });
            }
            Err(err) => {
                let reason = err.to_string();
                history.mark_op_failed(op_id, &reason)?;
                tracing::warn!(
                    path = %RedactedPath(&item.from),
                    error = %reason,
                    "pemindahan berkas gagal, melanjutkan berkas berikutnya"
                );
                summary.failed += 1;
                summary.records.push(ExecutionRecord {
                    from: item.from.clone(),
                    to: Some(item.to.clone()),
                    outcome: ItemOutcome::Failed { reason },
                    warnings: Vec::new(),
                });
            }
        }
    }

    if let Some(active_batch_id) = batch_id {
        let text = format!(
            "{} berhasil, {} dilewati, {} perlu scan ulang, {} gagal",
            summary.succeeded, summary.skipped, summary.needs_rescan, summary.failed
        );
        history.finish_batch(active_batch_id, &text)?;
    }

    tracing::info!(
        batch_id = ?summary.batch_id,
        dry_run = summary.dry_run,
        succeeded = summary.succeeded,
        skipped = summary.skipped,
        needs_rescan = summary.needs_rescan,
        failed = summary.failed,
        cancelled = summary.cancelled,
        "eksekusi organizer selesai"
    );

    Ok(summary)
}

/// Memindahkan daftar berkas duplikat terpilih ke Recycle Bin / Trash secara best-effort (T4.12, T4.14).
pub fn execute_dedup_trash(
    targets: &[FileEntry],
    config: &ExecutionConfig,
    history: &HistoryStore,
    control: &ScanControl,
) -> Result<ExecutionSummary> {
    let batch_id = if config.dry_run {
        None
    } else {
        Some(history.begin_batch(BatchKind::Dedupe)?)
    };

    let mut summary = ExecutionSummary {
        batch_id,
        dry_run: config.dry_run,
        total: targets.len(),
        succeeded: 0,
        skipped: 0,
        needs_rescan: 0,
        failed: 0,
        cancelled: false,
        storage_warnings: Vec::new(),
        records: Vec::with_capacity(targets.len()),
    };

    for entry in targets {
        if control.check() == ControlState::Cancelled {
            summary.cancelled = true;
            break;
        }

        let storage_warns = match validate_trash_operation(&config.safety_policy, entry) {
            Ok(warns) => warns,
            Err(SfoError::NeedsRescan) => {
                summary.needs_rescan += 1;
                summary.records.push(ExecutionRecord {
                    from: entry.path.clone(),
                    to: None,
                    outcome: ItemOutcome::NeedsRescan,
                    warnings: vec![
                        "ukuran atau mtime berubah sejak scan; perlu scan ulang".to_owned()
                    ],
                });
                continue;
            }
            Err(err) => {
                summary.failed += 1;
                summary.records.push(ExecutionRecord {
                    from: entry.path.clone(),
                    to: None,
                    outcome: ItemOutcome::Failed {
                        reason: err.to_string(),
                    },
                    warnings: Vec::new(),
                });
                continue;
            }
        };

        summary.storage_warnings.extend(storage_warns);

        if config.dry_run {
            summary.records.push(ExecutionRecord {
                from: entry.path.clone(),
                to: None,
                outcome: ItemOutcome::DryRunPlanned,
                warnings: Vec::new(),
            });
            continue;
        }

        let Some(active_batch_id) = batch_id else {
            continue;
        };
        let op_id = history.record_pending_op(active_batch_id, OpKind::Trash, &entry.path, None)?;

        match move_to_trash(&entry.path, &config.retry_policy) {
            Ok(()) => {
                history.mark_op_done(op_id)?;
                summary.succeeded += 1;
                summary.records.push(ExecutionRecord {
                    from: entry.path.clone(),
                    to: None,
                    outcome: ItemOutcome::Succeeded,
                    warnings: Vec::new(),
                });
            }
            Err(err) => {
                let reason = err.to_string();
                history.mark_op_failed(op_id, &reason)?;
                tracing::warn!(
                    path = %RedactedPath(&entry.path),
                    error = %reason,
                    "pemindahan ke Trash gagal, melanjutkan berkas berikutnya"
                );
                summary.failed += 1;
                summary.records.push(ExecutionRecord {
                    from: entry.path.clone(),
                    to: None,
                    outcome: ItemOutcome::Failed { reason },
                    warnings: Vec::new(),
                });
            }
        }
    }

    if let Some(active_batch_id) = batch_id {
        let text = format!(
            "{} dipindah ke Trash, {} perlu scan ulang, {} gagal",
            summary.succeeded, summary.needs_rescan, summary.failed
        );
        history.finish_batch(active_batch_id, &text)?;
    }

    tracing::info!(
        batch_id = ?summary.batch_id,
        dry_run = summary.dry_run,
        succeeded = summary.succeeded,
        needs_rescan = summary.needs_rescan,
        failed = summary.failed,
        cancelled = summary.cancelled,
        "eksekusi dedup Trash selesai"
    );

    Ok(summary)
}

/// Mengganti berkas duplikat terpilih dengan hardlink menuju master masing-masing (T4.16).
///
/// Mewajibkan `confirmed_separate_warning == true` bila `dry_run == false` karena
/// perubahan pada satu hardlink memengaruhi seluruh entri lain yang berbagi inode.
pub fn execute_dedup_hardlink(
    replacements: &[HardlinkReplacement],
    confirmed_separate_warning: bool,
    config: &ExecutionConfig,
    history: &HistoryStore,
    control: &ScanControl,
) -> Result<ExecutionSummary> {
    if !config.dry_run && !confirmed_separate_warning {
        return Err(SfoError::SafetyViolation(
            "penggantian hardlink memerlukan konfirmasi peringatan terpisah".to_owned(),
        ));
    }

    let batch_id = if config.dry_run {
        None
    } else {
        Some(history.begin_batch(BatchKind::Dedupe)?)
    };

    let mut summary = ExecutionSummary {
        batch_id,
        dry_run: config.dry_run,
        total: replacements.len(),
        succeeded: 0,
        skipped: 0,
        needs_rescan: 0,
        failed: 0,
        cancelled: false,
        storage_warnings: Vec::new(),
        records: Vec::with_capacity(replacements.len()),
    };

    for item in replacements {
        if control.check() == ControlState::Cancelled {
            summary.cancelled = true;
            break;
        }

        // Validasi safety untuk kedua path (master dan duplicate).
        if let Err(err) = config
            .safety_policy
            .blacklist
            .ensure_allowed(&item.master.path)
        {
            summary.failed += 1;
            summary.records.push(ExecutionRecord {
                from: item.duplicate.path.clone(),
                to: Some(item.master.path.clone()),
                outcome: ItemOutcome::Failed {
                    reason: err.to_string(),
                },
                warnings: Vec::new(),
            });
            continue;
        }

        let storage_warns = match validate_trash_operation(&config.safety_policy, &item.duplicate) {
            Ok(warns) => warns,
            Err(SfoError::NeedsRescan) => {
                summary.needs_rescan += 1;
                summary.records.push(ExecutionRecord {
                    from: item.duplicate.path.clone(),
                    to: Some(item.master.path.clone()),
                    outcome: ItemOutcome::NeedsRescan,
                    warnings: vec![
                        "ukuran atau mtime berubah sejak scan; perlu scan ulang".to_owned()
                    ],
                });
                continue;
            }
            Err(err) => {
                summary.failed += 1;
                summary.records.push(ExecutionRecord {
                    from: item.duplicate.path.clone(),
                    to: Some(item.master.path.clone()),
                    outcome: ItemOutcome::Failed {
                        reason: err.to_string(),
                    },
                    warnings: Vec::new(),
                });
                continue;
            }
        };
        summary.storage_warnings.extend(storage_warns);

        if config.dry_run {
            summary.records.push(ExecutionRecord {
                from: item.duplicate.path.clone(),
                to: Some(item.master.path.clone()),
                outcome: ItemOutcome::DryRunPlanned,
                warnings: Vec::new(),
            });
            continue;
        }

        let Some(active_batch_id) = batch_id else {
            continue;
        };
        let op_id = history.record_pending_op(
            active_batch_id,
            OpKind::Link,
            &item.duplicate.path,
            Some(&item.master.path),
        )?;

        match replace_duplicate_with_hardlink(
            &item.master,
            &item.duplicate,
            item.expected_hash,
            &config.retry_policy,
        ) {
            Ok(()) => {
                history.mark_op_done(op_id)?;
                summary.succeeded += 1;
                summary.records.push(ExecutionRecord {
                    from: item.duplicate.path.clone(),
                    to: Some(item.master.path.clone()),
                    outcome: ItemOutcome::Succeeded,
                    warnings: Vec::new(),
                });
            }
            Err(SfoError::NeedsRescan) => {
                let reason = "berkas berubah sebelum pembuatan hardlink; perlu scan ulang";
                history.mark_op_failed(op_id, reason)?;
                summary.needs_rescan += 1;
                summary.records.push(ExecutionRecord {
                    from: item.duplicate.path.clone(),
                    to: Some(item.master.path.clone()),
                    outcome: ItemOutcome::NeedsRescan,
                    warnings: vec![reason.to_owned()],
                });
            }
            Err(err) => {
                let reason = err.to_string();
                history.mark_op_failed(op_id, &reason)?;
                summary.failed += 1;
                summary.records.push(ExecutionRecord {
                    from: item.duplicate.path.clone(),
                    to: Some(item.master.path.clone()),
                    outcome: ItemOutcome::Failed { reason },
                    warnings: Vec::new(),
                });
            }
        }
    }

    if let Some(active_batch_id) = batch_id {
        let text = format!(
            "{} diganti hardlink, {} perlu scan ulang, {} gagal",
            summary.succeeded, summary.needs_rescan, summary.failed
        );
        history.finish_batch(active_batch_id, &text)?;
    }

    Ok(summary)
}
