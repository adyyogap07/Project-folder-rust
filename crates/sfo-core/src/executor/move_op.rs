//! Operasi move berkas dengan `rename` dan fallback lintas volume (T4.8, T4.15).

use std::fs;
use std::path::Path;

use crate::error::{Result, SfoError};
use crate::executor::retry::RetryPolicy;
use crate::executor::verify::copy_verify_replace;
use crate::logging::RedactedPath;
use crate::platform::{is_cross_device_error, preserve_attributes};

/// Hasil detail dari satu operasi pemindahan berkas.
#[derive(Debug, Clone)]
pub struct MoveOutcome {
    /// `true` jika pemindahan dilakukan lewat jalur copy-verify-delete lintas volume.
    pub cross_volume: bool,
    /// Peringatan atribut non-fatal (jika ada atribut yang tidak didukung platform).
    pub warnings: Vec<String>,
}

/// Memindahkan satu berkas dari `src` ke `dst`.
///
/// - Tidak pernah menimpa `dst` jika sudah ada.
/// - Mencoba `fs::rename` terlebih dahulu dengan retry file terkunci (Windows).
/// - Jika `rename` gagal karena lintas volume (`EXDEV` / `ERROR_NOT_SAME_DEVICE`),
///   otomatis beralih ke `copy_verify_replace`.
pub fn move_file(src: &Path, dst: &Path, retry: &RetryPolicy) -> Result<MoveOutcome> {
    if !src.exists() {
        return Err(SfoError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "berkas sumber tidak ditemukan",
        )));
    }

    if dst.exists() {
        return Err(SfoError::SafetyViolation(format!(
            "berkas tujuan '{}' sudah ada; penimpaan dilarang",
            RedactedPath(dst)
        )));
    }

    if let Some(dst_parent) = dst.parent() {
        if !dst_parent.as_os_str().is_empty() {
            fs::create_dir_all(dst_parent)?;
        }
    }

    match retry.run(|| fs::rename(src, dst)) {
        Ok(()) => {
            // `rename` di volume yang sama mempertahankan inode; tetap panggil best-effort
            // untuk kasus tertentu jika dibutuhkan, atau kembalikan sukses bersih.
            let _ = preserve_attributes;
            Ok(MoveOutcome {
                cross_volume: false,
                warnings: Vec::new(),
            })
        }
        Err(err) if is_cross_device_error(&err) => {
            let warnings = copy_verify_replace(src, dst, retry)?;
            Ok(MoveOutcome {
                cross_volume: true,
                warnings,
            })
        }
        Err(err) => Err(SfoError::Io(err)),
    }
}
