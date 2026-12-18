//! Operasi hapus default ke Recycle Bin / Trash melalui crate `trash` (T4.12).

use std::io;
use std::path::Path;

use crate::error::{Result, SfoError};
use crate::executor::retry::RetryPolicy;

/// Memindahkan berkas ke Recycle Bin (Windows) atau Trash (macOS/Linux).
///
/// Tidak menggunakan penghapusan permanen.
pub fn move_to_trash(path: &Path, retry: &RetryPolicy) -> Result<()> {
    retry
        .run(|| trash::delete(path).map_err(|err| io::Error::other(err.to_string())))
        .map_err(|err| SfoError::Trash(err.to_string()))
}
