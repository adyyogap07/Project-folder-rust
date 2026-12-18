//! Lapisan keamanan (`safety`) untuk memvalidasi path dan operasi berkas (Epik 4A).
//!
//! Urutan pengecekan sesuai DESAIN.md bagian 9.1:
//! 1. Blacklist folder sistem (setelah `canonicalize` / normalisasi)
//! 2. Pengecekan symlink / path traversal
//! 3. Deteksi path jaringan (NAS/SMB/NFS) atau media USB (peringatan)
//! 4. Pengecekan izin tulis
//! 5. Pengecekan ruang disk cukup untuk copy-verify lintas volume
//! 6. Pengecekan ulang ukuran dan mtime sebelum eksekusi (`NeedsRescan` jika berubah)

pub mod blacklist;
pub mod disk_space;
pub mod network_path;

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{Result, SfoError};
use crate::logging::RedactedPath;
use crate::model::FileEntry;

pub use blacklist::{is_same_or_descendant, normalize_path, SystemBlacklist};
pub use disk_space::{available_disk_space, check_disk_space};
pub use network_path::{check_storage_warning, StorageWarning};

/// Kebijakan keamanan yang digunakan sebelum eksekusi operasi destruktif.
#[derive(Debug, Clone, Default)]
pub struct SafetyPolicy {
    /// Blacklist folder sistem dan pengecualian tambahan.
    pub blacklist: SystemBlacklist,
    /// Izinkan operasi terhadap symlink (default: `false`).
    pub allow_symlinks: bool,
}

/// Memeriksa bahwa `candidate` (setelah dinormalisasi) berada di dalam `target_root` (T4.3).
pub fn check_path_traversal(target_root: &Path, candidate: &Path) -> Result<PathBuf> {
    let norm_root = normalize_path(target_root)?;
    let norm_candidate = normalize_path(candidate)?;

    if !is_same_or_descendant(&norm_candidate, &norm_root) {
        return Err(SfoError::SafetyViolation(format!(
            "path tujuan '{}' berada di luar folder target",
            RedactedPath(candidate)
        )));
    }
    Ok(norm_candidate)
}

/// Memeriksa izin tulis pada path berkas atau direktori leluhur terdekatnya (T4.4).
pub fn check_write_permission(path: &Path) -> Result<()> {
    if path.exists() {
        let meta = fs::symlink_metadata(path)?;
        if meta.permissions().readonly() {
            return Err(SfoError::SafetyViolation(format!(
                "tidak ada izin tulis pada '{}'",
                RedactedPath(path)
            )));
        }
        if let Some(parent) = path.parent() {
            if parent.exists() && fs::metadata(parent)?.permissions().readonly() {
                return Err(SfoError::SafetyViolation(format!(
                    "folder induk '{}' bersifat hanya-baca",
                    RedactedPath(parent)
                )));
            }
        }
        return Ok(());
    }

    // Jika target belum ada, periksa leluhur terdalam yang ada.
    let mut probe = path;
    while !probe.exists() {
        match probe.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => probe = parent,
            _ => break,
        }
    }

    if probe.exists() && fs::metadata(probe)?.permissions().readonly() {
        return Err(SfoError::SafetyViolation(format!(
            "folder tujuan '{}' tidak memiliki izin tulis",
            RedactedPath(probe)
        )));
    }

    Ok(())
}

/// Memastikan ukuran dan mtime berkas saat ini sama persis dengan data saat scan (T4.6).
///
/// Jika berkas hilang atau telah berubah, mengembalikan `SfoError::NeedsRescan`
/// sehingga pemanggil melewatinya dan menandai "perlu scan ulang".
pub fn verify_file_unchanged(entry: &FileEntry) -> Result<()> {
    let meta = match fs::symlink_metadata(&entry.path) {
        Ok(m) => m,
        Err(_) => return Err(SfoError::NeedsRescan),
    };

    if meta.len() != entry.size {
        return Err(SfoError::NeedsRescan);
    }

    let current_mtime = meta.modified()?;
    if current_mtime != entry.modified {
        return Err(SfoError::NeedsRescan);
    }

    Ok(())
}

/// Menjalankan seluruh pemeriksaan safety (T4.1–T4.7) sebelum operasi move `src -> dst`.
///
/// Mengembalikan daftar peringatan jaringan/USB (jika ada).
pub fn validate_move_operation(
    policy: &SafetyPolicy,
    src_entry: &FileEntry,
    dst: &Path,
    target_root: Option<&Path>,
) -> Result<Vec<StorageWarning>> {
    // 1. Blacklist sistem pada sumber dan tujuan.
    policy.blacklist.ensure_allowed(&src_entry.path)?;
    policy.blacklist.ensure_allowed(dst)?;

    // 2. Cek symlink pada sumber (jika tidak diizinkan).
    let src_meta = match fs::symlink_metadata(&src_entry.path) {
        Ok(m) => m,
        Err(err) => {
            if err.kind() == std::io::ErrorKind::NotFound {
                return Err(SfoError::NeedsRescan);
            }
            return Err(SfoError::Io(err));
        }
    };
    if src_meta.file_type().is_symlink() && !policy.allow_symlinks {
        return Err(SfoError::SafetyViolation(
            "operasi pada symlink tidak diizinkan".to_owned(),
        ));
    }

    // 3. Pengecekan path traversal terhadap folder tujuan.
    if let Some(root) = target_root {
        policy.blacklist.ensure_allowed(root)?;
        check_path_traversal(root, dst)?;
    }

    // 4. Peringatan jaringan/USB.
    let mut warnings = Vec::new();
    if let Some(w) = check_storage_warning(&src_entry.path) {
        warnings.push(w);
    }
    if let Some(w) = check_storage_warning(dst) {
        warnings.push(w);
    }

    // 5. Cek izin tulis pada sumber dan tujuan.
    check_write_permission(&src_entry.path)?;
    check_write_permission(dst)?;

    // 6. Cek kesegaran berkas (ukuran & mtime harus sama dengan saat scan).
    verify_file_unchanged(src_entry)?;

    Ok(warnings)
}

/// Menjalankan pemeriksaan safety sebelum memindahkan berkas ke Trash.
pub fn validate_trash_operation(
    policy: &SafetyPolicy,
    entry: &FileEntry,
) -> Result<Vec<StorageWarning>> {
    policy.blacklist.ensure_allowed(&entry.path)?;

    let meta = match fs::symlink_metadata(&entry.path) {
        Ok(m) => m,
        Err(err) => {
            if err.kind() == std::io::ErrorKind::NotFound {
                return Err(SfoError::NeedsRescan);
            }
            return Err(SfoError::Io(err));
        }
    };
    if meta.file_type().is_symlink() && !policy.allow_symlinks {
        return Err(SfoError::SafetyViolation(
            "operasi Trash pada symlink tidak diizinkan".to_owned(),
        ));
    }

    let mut warnings = Vec::new();
    if let Some(w) = check_storage_warning(&entry.path) {
        warnings.push(w);
    }

    check_write_permission(&entry.path)?;
    verify_file_unchanged(entry)?;

    Ok(warnings)
}
