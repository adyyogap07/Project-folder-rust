//! Modul pemindaian berkas (`scanner`) berbasis `ignore`.
//!
//! Fitur utama:
//! - Multi-folder, exclude pattern bergaya `.gitignore`, dan filter ekstensi (T1.1)
//! - Filter ukuran minimum default 1 MB (T1.2)
//! - Symlink tidak diikuti secara default (T1.3)
//! - Aman terhadap path non-UTF-8, nama panjang, dan permission error (T1.4)
//! - Progress reporting melalui `crossbeam-channel` (T1.5)
//! - Kontrol pause, resume, dan cancel lewat `ScanControl` (T1.6)
//! - Pengambilan `FileId` lintas platform untuk deteksi hardlink (T1.7)
//! - Deteksi path jaringan (SMB/NFS) dan USB dengan pengiriman peringatan ke UI (T1.8)

pub mod control;
pub mod filter;
pub mod progress;

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use crossbeam_channel::Sender;
use ignore::WalkBuilder;

use crate::error::{Result, SfoError};
use crate::logging::RedactedPath;
use crate::model::{FileEntry, FileKind};
use crate::platform::get_file_id;
use crate::safety::{check_storage_warning, StorageWarning};

pub use control::{ControlState, ScanControl};
pub use filter::{ScanFilter, DEFAULT_MIN_SIZE_BYTES, MIN_SIZE_1_KB, MIN_SIZE_ZERO};
pub use progress::{ScanEvent, ScanProgress, ScanSummary};

/// Interval default pengiriman event progres (jumlah berkas).
const DEFAULT_PROGRESS_BATCH: u64 = 64;
/// Interval waktu maksimum antar event progres.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// Catatan entri yang dilewati karena error non-fatal saat pemindaian.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanSkipError {
    /// Path yang gagal diproses (jika tersedia dari error).
    pub path: Option<PathBuf>,
    /// Alasan kegagalan yang dapat dibaca.
    pub reason: String,
}

/// Konfigurasi pemindaian.
#[derive(Debug, Clone)]
pub struct ScanConfig {
    /// Satu atau beberapa folder sumber yang akan dipindai.
    pub roots: Vec<PathBuf>,
    /// Filter ukuran, ekstensi, exclude pattern, sub-folder, dan symlink.
    pub filter: ScanFilter,
    /// Jumlah berkas per pembaruan progres.
    pub progress_batch_size: u64,
}

impl ScanConfig {
    /// Membuat konfigurasi pemindaian dengan filter default (min 1 MB, symlink tidak diikuti).
    pub fn new(roots: Vec<PathBuf>) -> Self {
        Self {
            roots,
            filter: ScanFilter::default(),
            progress_batch_size: DEFAULT_PROGRESS_BATCH,
        }
    }

    /// Menetapkan `ScanFilter` khusus.
    pub fn with_filter(mut self, filter: ScanFilter) -> Self {
        self.filter = filter;
        self
    }

    /// Menetapkan ukuran batch untuk pembaruan progres (minimal 1).
    pub fn with_progress_batch_size(mut self, batch_size: u64) -> Self {
        self.progress_batch_size = batch_size.max(1);
        self
    }
}

/// Hasil lengkap satu sesi pemindaian.
#[derive(Debug, Clone)]
pub struct ScanResult {
    /// Daftar berkas yang lolos filter.
    pub entries: Vec<FileEntry>,
    /// Peringatan media penyimpanan (jaringan/USB) untuk folder sumber.
    pub warnings: Vec<StorageWarning>,
    /// Daftar error non-fatal (permission denied, symlink loop, dll.) yang dilewati.
    pub errors: Vec<ScanSkipError>,
    /// Ringkasan statistik pemindaian.
    pub summary: ScanSummary,
}

/// Menjalankan pemindaian berkas sesuai `config`.
///
/// - `control`: kontrol pause/resume/cancel.
/// - `events`: channel opsional untuk mengirim peringatan, progres, dan ringkasan ke UI.
pub fn scan(
    config: &ScanConfig,
    control: &ScanControl,
    events: Option<&Sender<ScanEvent>>,
) -> Result<ScanResult> {
    if config.roots.is_empty() {
        return Err(SfoError::InvalidConfig(
            "minimal satu folder sumber harus dipilih".to_owned(),
        ));
    }

    let started_at = Instant::now();
    let mut last_progress_emit = started_at;
    let progress_batch = config.progress_batch_size.max(1);
    let allowed_extensions = config.filter.normalized_extension_set();

    let mut entries = Vec::new();
    let mut warnings = Vec::new();
    let mut errors = Vec::new();
    let mut files_scanned: u64 = 0;
    let mut total_bytes: u64 = 0;
    let mut skipped_errors: u64 = 0;
    let mut cancelled = false;

    // 1. Periksa peringatan jaringan/USB untuk setiap folder sumber (T1.8).
    for root in &config.roots {
        if let Some(warning) = check_storage_warning(root) {
            tracing::warn!(
                kind = ?warning.kind,
                path = %RedactedPath(&warning.path),
                "peringatan penyimpanan pada folder sumber"
            );
            tracing::debug!(full_path = ?warning.path, kind = ?warning.kind, "detail path peringatan");
            emit_event(events, ScanEvent::Warning(warning.clone()));
            warnings.push(warning);
        }
    }

    // 2. Pindai setiap folder sumber.
    'roots: for root in &config.roots {
        if control.check() == ControlState::Cancelled {
            cancelled = true;
            break 'roots;
        }

        if !root.exists() {
            skipped_errors += 1;
            errors.push(ScanSkipError {
                path: Some(root.clone()),
                reason: "folder sumber tidak ditemukan".to_owned(),
            });
            tracing::warn!(path = %RedactedPath(root), "folder sumber tidak ditemukan, dilewati");
            continue;
        }

        let mut builder = WalkBuilder::new(root);
        builder
            .standard_filters(false)
            .hidden(!config.filter.include_hidden)
            .git_ignore(config.filter.respect_gitignore)
            .git_global(config.filter.respect_gitignore)
            .git_exclude(config.filter.respect_gitignore)
            .follow_links(config.filter.follow_symlinks);

        if !config.filter.include_subfolders {
            builder.max_depth(Some(1));
        }

        if let Some(overrides) = config.filter.build_overrides(root)? {
            builder.overrides(overrides);
        }

        let walker = builder.build();

        for dir_entry_result in walker {
            // Cek pause/cancel sebelum mulai memproses entri berikutnya agar
            // entri yang sedang diproses selalu tuntas dengan rapi (T1.6).
            if control.check() == ControlState::Cancelled {
                cancelled = true;
                break 'roots;
            }

            let dir_entry = match dir_entry_result {
                Ok(entry) => entry,
                Err(err) => {
                    skipped_errors += 1;
                    let reason = err.to_string();
                    tracing::warn!(error = %reason, "entri dilewati karena error traversal");
                    errors.push(ScanSkipError { path: None, reason });
                    continue;
                }
            };

            let Some(file_type) = dir_entry.file_type() else {
                continue;
            };

            // Lewati symlink bila `follow_symlinks == false` (T1.3).
            if file_type.is_symlink() && !config.filter.follow_symlinks {
                continue;
            }

            // Hanya kumpulkan berkas reguler.
            if !file_type.is_file() {
                continue;
            }

            let path = dir_entry.path();

            // Filter ekstensi sebelum membaca metadata/FileId untuk efisiensi.
            if !ScanFilter::matches_extension(&allowed_extensions, path) {
                continue;
            }

            let metadata = match dir_entry.metadata() {
                Ok(meta) => meta,
                Err(err) => {
                    skipped_errors += 1;
                    let reason = err.to_string();
                    tracing::warn!(
                        path = %RedactedPath(path),
                        error = %reason,
                        "gagal membaca metadata berkas, dilewati"
                    );
                    tracing::debug!(full_path = ?path, error = %reason, "detail error metadata");
                    errors.push(ScanSkipError {
                        path: Some(path.to_path_buf()),
                        reason,
                    });
                    continue;
                }
            };

            let size = metadata.len();
            if !config.filter.matches_size(size) {
                continue;
            }

            let file_id = match get_file_id(path) {
                Ok(id) => id,
                Err(err) => {
                    skipped_errors += 1;
                    let reason = err.to_string();
                    tracing::warn!(
                        path = %RedactedPath(path),
                        error = %reason,
                        "gagal membaca FileId, dilewati"
                    );
                    tracing::debug!(full_path = ?path, error = %reason, "detail error FileId");
                    errors.push(ScanSkipError {
                        path: Some(path.to_path_buf()),
                        reason,
                    });
                    continue;
                }
            };

            let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            let created = metadata.created().ok();
            let kind = FileKind::from_path(path);

            entries.push(FileEntry {
                path: path.to_path_buf(),
                size,
                modified,
                created,
                kind,
                file_id,
            });

            files_scanned += 1;
            total_bytes = total_bytes.saturating_add(size);

            // Kirim event progres berkala (T1.5).
            let now = Instant::now();
            if files_scanned.is_multiple_of(progress_batch)
                || now.duration_since(last_progress_emit) >= PROGRESS_INTERVAL
            {
                let elapsed = now.duration_since(started_at);
                emit_event(
                    events,
                    ScanEvent::Progress(ScanProgress {
                        files_scanned,
                        total_bytes,
                        files_per_sec: ScanProgress::compute_rate(files_scanned, elapsed),
                        skipped_errors,
                        finished: false,
                        cancelled: false,
                    }),
                );
                last_progress_emit = now;
            }
        }
    }

    let elapsed = started_at.elapsed();
    let files_per_sec = ScanProgress::compute_rate(files_scanned, elapsed);
    let elapsed_ms = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);

    emit_event(
        events,
        ScanEvent::Progress(ScanProgress {
            files_scanned,
            total_bytes,
            files_per_sec,
            skipped_errors,
            finished: true,
            cancelled,
        }),
    );

    let summary = ScanSummary {
        files_scanned,
        total_bytes,
        skipped_errors,
        files_per_sec,
        elapsed_ms,
        cancelled,
    };

    tracing::info!(
        files_scanned = summary.files_scanned,
        total_bytes = summary.total_bytes,
        skipped_errors = summary.skipped_errors,
        cancelled = summary.cancelled,
        elapsed_ms = summary.elapsed_ms,
        "pemindaian selesai"
    );

    emit_event(events, ScanEvent::Finished(summary.clone()));

    Ok(ScanResult {
        entries,
        warnings,
        errors,
        summary,
    })
}

fn emit_event(sender: Option<&Sender<ScanEvent>>, event: ScanEvent) {
    if let Some(tx) = sender {
        // Abaikan error jika receiver sudah ditutup agar scanner tidak pernah panic.
        let _ = tx.send(event);
    }
}
