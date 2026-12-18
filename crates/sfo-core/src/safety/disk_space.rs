//! Pengecekan ruang disk yang tersedia untuk operasi copy-verify lintas volume (T4.5).

use std::path::Path;

use crate::error::{Result, SfoError};

/// Mengembalikan jumlah byte ruang kosong yang tersedia pada volume tempat `path` berada.
///
/// Jika `path` belum ada di disk, mencari leluhur terdalam yang sudah ada.
pub fn available_disk_space(path: &Path) -> Result<u64> {
    let mut probe = path;
    while !probe.exists() {
        match probe.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => probe = parent,
            _ => break,
        }
    }
    Ok(fs2::available_space(probe)?)
}

/// Memastikan ruang disk di `target_path` mencukupi untuk menulis `required_bytes`.
pub fn check_disk_space(target_path: &Path, required_bytes: u64) -> Result<()> {
    if required_bytes == 0 {
        return Ok(());
    }
    let available = available_disk_space(target_path)?;
    if available < required_bytes {
        return Err(SfoError::InsufficientDiskSpace {
            required: required_bytes,
            available,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_space_check_rejects_impossibly_large_requirement() {
        let dir = tempfile::TempDir::new().unwrap();
        assert!(check_disk_space(dir.path(), 1).is_ok());
        let err = check_disk_space(dir.path(), u64::MAX).unwrap_err();
        assert!(matches!(err, SfoError::InsufficientDiskSpace { .. }));
    }
}
