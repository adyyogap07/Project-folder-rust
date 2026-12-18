//! Watcher folder real-time dengan debounce, pengecekan stabilitas berkas,
//! dan kewajiban memakai profile yang disetujui pengguna (T11.2, T11.3).

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crossbeam_channel::{unbounded, Receiver};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::error::{Result, SfoError};
use crate::executor::{execute_organize_plan, ExecutionConfig, ExecutionSummary, SFO_TMP_SUFFIX};
use crate::history::HistoryStore;
use crate::logging::RedactedPath;
use crate::model::{FileEntry, FileKind};
use crate::organizer::build_plan;
use crate::platform::get_file_id;
use crate::profile::OrganizerProfile;
use crate::safety::{is_same_or_descendant, SafetyPolicy};
use crate::scanner::{ScanControl, DEFAULT_MIN_SIZE_BYTES};

/// Durasi debounce default setelah event filesystem terakhir (2 detik).
pub const DEFAULT_WATCH_DEBOUNCE: Duration = Duration::from_secs(2);
/// Durasi stabilitas ukuran & mtime minimum sebelum berkas dianggap selesai ditulis (500 ms).
pub const DEFAULT_STABILITY_DELAY: Duration = Duration::from_millis(500);

/// Konfigurasi watcher folder otomatis (T11.2, T11.3).
#[derive(Debug, Clone)]
pub struct WatchConfig {
    /// Folder yang dipantau.
    pub watch_dirs: Vec<PathBuf>,
    /// Folder tujuan hasil auto-organize.
    pub target_root: PathBuf,
    /// Nama profile yang tersimpan di `HistoryStore`.
    pub approved_profile_name: String,
    /// Harus `true` sebagai tanda pengguna secara eksplisit menyetujui auto-organize
    /// dengan profile tersebut (T11.3).
    pub profile_approved_by_user: bool,
    /// Jika `true`, hanya menjalankan dry-run tanpa memindahkan berkas (default: `true`).
    pub dry_run: bool,
    /// Lama jeda debounce setelah event tulis terakhir.
    pub debounce: Duration,
    /// Lama jeda pengecekan stabilitas ukuran & mtime berkas.
    pub stability_delay: Duration,
    /// Batas ukuran minimum berkas (default: 1 MB).
    pub min_size: u64,
    /// Pantau sub-folder secara rekursif (default: `false`).
    pub recursive: bool,
}

impl WatchConfig {
    /// Membuat konfigurasi watcher aman dengan `dry_run = true` dan `profile_approved_by_user = false`.
    pub fn new(
        watch_dirs: Vec<PathBuf>,
        target_root: PathBuf,
        approved_profile_name: impl Into<String>,
    ) -> Self {
        Self {
            watch_dirs,
            target_root,
            approved_profile_name: approved_profile_name.into(),
            profile_approved_by_user: false,
            dry_run: true,
            debounce: DEFAULT_WATCH_DEBOUNCE,
            stability_delay: DEFAULT_STABILITY_DELAY,
            min_size: DEFAULT_MIN_SIZE_BYTES,
            recursive: false,
        }
    }
}

/// Memeriksa apakah berkas tampak sebagai unduhan parsial, file kunci aplikasi, atau file sementara (T11.2).
pub fn is_transient_in_progress_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();

    lower.starts_with("~$")
        || lower == ".ds_store"
        || lower == "thumbs.db"
        || lower.ends_with(SFO_TMP_SUFFIX)
        || lower.ends_with(".part")
        || lower.ends_with(".crdownload")
        || lower.ends_with(".download")
        || lower.ends_with(".opdownload")
        || lower.ends_with(".partial")
        || lower.ends_with(".tmp")
        || lower.ends_with(".swp")
        || lower.ends_with(".swx")
}

#[derive(Debug, Clone)]
struct PendingWatchItem {
    last_event: Instant,
    snapshot: Option<(u64, SystemTime)>,
    stable_since: Option<Instant>,
}

/// Pelacak debounce dan stabilitas ukuran/mtime untuk mencegah pemrosesan berkas
/// yang masih ditulis oleh proses lain (T11.2).
#[derive(Debug, Default)]
pub struct DebounceTracker {
    pending: HashMap<PathBuf, PendingWatchItem>,
}

impl DebounceTracker {
    /// Mencatat event pembuatan/perubahan berkas dan mengatur ulang timer debounce.
    pub fn record_event(&mut self, path: PathBuf, now: Instant) {
        if is_transient_in_progress_file(&path) {
            return;
        }
        self.pending.insert(
            path,
            PendingWatchItem {
                last_event: now,
                snapshot: None,
                stable_since: None,
            },
        );
    }

    /// Mengembalikan jumlah path yang sedang menunggu debounce/stabilitas.
    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Mengambil berkas yang sudah melewati masa `debounce`, tidak berubah ukuran/mtime
    /// selama `stability_delay`, dan dapat dibuka tanpa lock eksklusif.
    pub fn poll_ready(
        &mut self,
        now: Instant,
        debounce: Duration,
        stability_delay: Duration,
    ) -> Vec<PathBuf> {
        let keys: Vec<PathBuf> = self.pending.keys().cloned().collect();
        let mut ready = Vec::new();

        for path in keys {
            let Some(item) = self.pending.get_mut(&path) else {
                continue;
            };
            if now.duration_since(item.last_event) < debounce {
                continue;
            }

            if is_transient_in_progress_file(&path) {
                self.pending.remove(&path);
                continue;
            }

            let Ok(meta) = fs::symlink_metadata(&path) else {
                self.pending.remove(&path);
                continue;
            };
            if !meta.is_file() {
                self.pending.remove(&path);
                continue;
            }

            let size = meta.len();
            let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            let current_snap = (size, mtime);

            match item.snapshot {
                Some(prev) if prev == current_snap => {
                    let stable_start = item.stable_since.get_or_insert(now);
                    if now.duration_since(*stable_start) >= stability_delay
                        && is_file_readable_without_lock(&path)
                    {
                        ready.push(path.clone());
                        self.pending.remove(&path);
                    }
                }
                _ => {
                    // Ukuran atau mtime baru saja berubah -> mulai jendela stabilitas baru.
                    item.snapshot = Some(current_snap);
                    item.stable_since = Some(now);
                }
            }
        }

        ready
    }
}

fn is_file_readable_without_lock(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Buka dengan READ; jika penulis memegang share_mode(0), operasi ini akan gagal rapi.
        OpenOptions::new()
            .read(true)
            .share_mode(1 | 2 | 4) // FILE_SHARE_READ | WRITE | DELETE
            .open(path)
            .is_ok()
    }
    #[cfg(not(windows))]
    {
        OpenOptions::new().read(true).open(path).is_ok()
    }
}

/// Mesin watcher folder real-time yang hanya mengizinkan auto-organize memakai profile disetujui (T11.2, T11.3).
pub struct FolderWatcher {
    config: WatchConfig,
    approved_profile: OrganizerProfile,
    history: std::sync::Arc<HistoryStore>,
    safety: SafetyPolicy,
    tracker: DebounceTracker,
    event_rx: Receiver<notify::Result<Event>>,
    _watcher: RecommendedWatcher,
}

impl FolderWatcher {
    /// Membangun `FolderWatcher` baru setelah memvalidasi persetujuan profile dan safety blacklist.
    pub fn new(config: WatchConfig, history: std::sync::Arc<HistoryStore>) -> Result<Self> {
        // T11.3: Wajib ada persetujuan eksplisit pengguna dan profile harus terdaftar di SQLite.
        if !config.profile_approved_by_user {
            return Err(SfoError::SafetyViolation(
                "auto-organize watcher ditolak: profile belum disetujui pengguna".to_owned(),
            ));
        }
        let approved_profile = history.load_profile(&config.approved_profile_name)?;

        if config.watch_dirs.is_empty() {
            return Err(SfoError::InvalidConfig(
                "minimal satu folder harus dipilih untuk watcher".to_owned(),
            ));
        }

        let safety = SafetyPolicy::default();
        safety.blacklist.ensure_allowed(&config.target_root)?;
        for dir in &config.watch_dirs {
            safety.blacklist.ensure_allowed(dir)?;
        }

        let (tx, rx) = unbounded::<notify::Result<Event>>();
        let mut watcher = notify::recommended_watcher(move |res| {
            let _ = tx.send(res);
        })
        .map_err(|err| SfoError::Io(std::io::Error::other(err.to_string())))?;

        let mode = if config.recursive {
            RecursiveMode::Recursive
        } else {
            RecursiveMode::NonRecursive
        };

        for dir in &config.watch_dirs {
            watcher
                .watch(dir, mode)
                .map_err(|err| SfoError::Io(std::io::Error::other(err.to_string())))?;
        }

        tracing::info!(
            watch_dirs = config.watch_dirs.len(),
            dry_run = config.dry_run,
            profile = %approved_profile.name,
            "folder watcher aktif"
        );

        Ok(Self {
            config,
            approved_profile,
            history,
            safety,
            tracker: DebounceTracker::default(),
            event_rx: rx,
            _watcher: watcher,
        })
    }

    /// Memeriksa event masuk dari OS, menerapkan debounce & stabilitas, lalu memproses berkas siap.
    pub fn poll_once(&mut self) -> Result<Option<ExecutionSummary>> {
        let now = Instant::now();

        while let Ok(ev_res) = self.event_rx.try_recv() {
            match ev_res {
                Ok(ev) => self.ingest_notify_event(ev, now),
                Err(err) => {
                    tracing::warn!(error = %err, "error event watcher dilewati");
                }
            }
        }

        let ready_paths =
            self.tracker
                .poll_ready(now, self.config.debounce, self.config.stability_delay);
        if ready_paths.is_empty() {
            return Ok(None);
        }

        let mut entries = Vec::new();
        for path in ready_paths {
            // Hindari loop auto-organize jika `target_root` berada di dalam folder pantauan.
            if is_same_or_descendant(&path, &self.config.target_root) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !meta.is_file() || meta.len() < self.config.min_size {
                continue;
            }
            let Ok(file_id) = get_file_id(&path) else {
                continue;
            };
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            let created = meta.created().ok();
            entries.push(FileEntry {
                kind: FileKind::from_path(&path),
                path,
                size: meta.len(),
                modified,
                created,
                file_id,
            });
        }

        if entries.is_empty() {
            return Ok(None);
        }

        let plan = build_plan(
            &entries,
            &self.config.target_root,
            &self.approved_profile.rules,
        )?;
        let exec_cfg = ExecutionConfig::default()
            .with_dry_run(self.config.dry_run)
            .with_safety_policy(self.safety.clone());
        let summary = execute_organize_plan(
            &plan,
            &entries,
            &exec_cfg,
            &self.history,
            &ScanControl::new(),
        )?;

        Ok(Some(summary))
    }

    /// Menjalankan loop pemantauan hingga `control.is_cancelled()` bernilai `true`.
    pub fn run_until_cancelled(
        &mut self,
        control: &ScanControl,
        poll_interval: Duration,
    ) -> Result<()> {
        while !control.is_cancelled() {
            if let Err(err) = self.poll_once() {
                tracing::warn!(error = %err, "siklus watcher menemui error non-fatal");
            }
            std::thread::sleep(poll_interval);
        }
        Ok(())
    }

    fn ingest_notify_event(&mut self, event: Event, now: Instant) {
        if !matches!(
            event.kind,
            EventKind::Create(_) | EventKind::Modify(_) | EventKind::Any
        ) {
            return;
        }
        for path in event.paths {
            if is_same_or_descendant(&path, &self.config.target_root) {
                continue;
            }
            tracing::debug!(path = %RedactedPath(&path), "event watcher tercatat untuk debounce");
            self.tracker.record_event(path, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transient_download_and_temp_extensions_are_ignored() {
        assert!(is_transient_in_progress_file(Path::new(
            "video.mp4.crdownload"
        )));
        assert!(is_transient_in_progress_file(Path::new("iso.part")));
        assert!(is_transient_in_progress_file(Path::new("~$dokumen.docx")));
        assert!(is_transient_in_progress_file(Path::new(".sfo-1-2.sfo-tmp")));
        assert!(!is_transient_in_progress_file(Path::new(
            "laporan_final.pdf"
        )));
    }

    #[test]
    fn debounce_tracker_waits_for_debounce_and_stability_windows() {
        let dir = tempfile::TempDir::new().unwrap();
        let file = dir.path().join("dokumen.txt");
        fs::write(&file, b"sedang ditulis").unwrap();

        let t0 = Instant::now();
        let mut tracker = DebounceTracker::default();
        tracker.record_event(file.clone(), t0);

        let debounce = Duration::from_secs(2);
        let stability = Duration::from_millis(500);

        // Sebelum debounce selesai -> belum siap.
        assert!(tracker
            .poll_ready(t0 + Duration::from_millis(500), debounce, stability)
            .is_empty());

        // Tepat setelah debounce -> mengambil snapshot pertama, belum siap sampai stability_delay.
        assert!(tracker
            .poll_ready(t0 + Duration::from_secs(2), debounce, stability)
            .is_empty());

        // Setelah stability_delay tanpa perubahan size/mtime -> siap diproses!
        let ready = tracker.poll_ready(t0 + Duration::from_millis(2600), debounce, stability);
        assert_eq!(ready, vec![file]);
        assert_eq!(tracker.pending_len(), 0);
    }
}
