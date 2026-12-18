//! Deteksi path jaringan (NAS/SMB/NFS) dan media lepas-pasang (USB).
//!
//! Digunakan bersama oleh `scanner` (T1.8) dan lapisan `safety` (T4.7) untuk
//! mengirim peringatan ke UI sebelum atau saat pemindaian berjalan.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::platform::{detect_storage_kind, StorageKind};

/// Peringatan penyimpanan untuk path sumber atau tujuan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageWarning {
    /// Path yang memicu peringatan.
    pub path: PathBuf,
    /// Jenis media penyimpanan (`Network` atau `Removable`).
    pub kind: StorageKind,
    /// Pesan ringkas yang dapat ditampilkan ke pengguna.
    pub message: String,
}

/// Memeriksa apakah path berada pada jaringan (SMB/NFS/UNC) atau USB/removable.
///
/// Mengembalikan `None` jika path berada pada penyimpanan lokal internal.
pub fn check_storage_warning(path: &Path) -> Option<StorageWarning> {
    let kind = detect_storage_kind(path);
    match kind {
        StorageKind::Local => None,
        StorageKind::Network => Some(StorageWarning {
            path: path.to_path_buf(),
            kind,
            message: "Path berada di penyimpanan jaringan (SMB/NFS/NAS); pemindaian bisa lebih lambat atau terputus.".to_owned(),
        }),
        StorageKind::Removable => Some(StorageWarning {
            path: path.to_path_buf(),
            kind,
            message: "Path berada di media eksternal (USB/removable); pastikan perangkat tidak dilepas selama proses.".to_owned(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn detects_unc_network_path_on_windows() {
        let warning = check_storage_warning(Path::new(r"\\nas-server\shared\photos"));
        assert!(warning.is_some());
        if let Some(w) = warning {
            assert_eq!(w.kind, StorageKind::Network);
        }
    }

    #[cfg(unix)]
    #[test]
    fn detects_smb_uri_as_network_on_unix() {
        let warning = check_storage_warning(Path::new("smb://nas.local/share"));
        assert!(warning.is_some());
        if let Some(w) = warning {
            assert_eq!(w.kind, StorageKind::Network);
        }
    }
}
