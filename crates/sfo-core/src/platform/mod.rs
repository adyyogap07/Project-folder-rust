//! Abstraksi lintas platform untuk identitas berkas (`FileId`) dan jenis media penyimpanan.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

/// Identitas unik sebuah berkas di dalam volume sistem berkas.
///
/// - Unix: `(dev, ino)`
/// - Windows: `(volume_serial, file_index)`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FileId {
    pub device: u64,
    pub inode: u64,
}

impl FileId {
    /// Membuat `FileId` baru.
    pub const fn new(device: u64, inode: u64) -> Self {
        Self { device, inode }
    }

    /// Serialisasi ke 16 byte big-endian (untuk penyimpanan BLOB di SQLite).
    pub fn to_bytes(self) -> [u8; 16] {
        let mut buf = [0u8; 16];
        buf[..8].copy_from_slice(&self.device.to_be_bytes());
        buf[8..].copy_from_slice(&self.inode.to_be_bytes());
        buf
    }

    /// Deserialisasi dari 16 byte big-endian.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != 16 {
            return None;
        }
        let mut dev_bytes = [0u8; 8];
        let mut ino_bytes = [0u8; 8];
        dev_bytes.copy_from_slice(&bytes[..8]);
        ino_bytes.copy_from_slice(&bytes[8..]);
        Some(Self {
            device: u64::from_be_bytes(dev_bytes),
            inode: u64::from_be_bytes(ino_bytes),
        })
    }
}

/// Jenis media penyimpanan tempat path berada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StorageKind {
    /// Penyimpanan lokal internal (SSD/HDD).
    Local,
    /// Penyimpanan jaringan (SMB/CIFS, NFS, UNC, NAS).
    Network,
    /// Media lepas-pasang / eksternal (USB flash drive, SD card).
    Removable,
}

/// Mengambil `FileId` untuk path yang diberikan.
pub fn get_file_id(path: &Path) -> io::Result<FileId> {
    #[cfg(unix)]
    {
        unix::get_file_id(path)
    }
    #[cfg(windows)]
    {
        windows::get_file_id(path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "platform tidak didukung untuk pengambilan FileId",
        ))
    }
}

/// Mendeteksi apakah path berada pada penyimpanan lokal, jaringan, atau USB/removable.
pub fn detect_storage_kind(path: &Path) -> StorageKind {
    #[cfg(unix)]
    {
        unix::detect_storage_kind(path)
    }
    #[cfg(windows)]
    {
        windows::detect_storage_kind(path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        StorageKind::Local
    }
}

/// Memeriksa apakah error berasal dari operasi `rename` lintas volume (`EXDEV` / `ERROR_NOT_SAME_DEVICE`).
pub fn is_cross_device_error(err: &io::Error) -> bool {
    #[cfg(unix)]
    {
        unix::is_cross_device_error(err)
    }
    #[cfg(windows)]
    {
        windows::is_cross_device_error(err)
    }
    #[cfg(not(any(unix, windows)))]
    {
        err.kind() == io::ErrorKind::CrossesDevices
    }
}

/// Memeriksa apakah error menandakan berkas sedang dikunci proses lain (Windows sharing/lock violation).
pub fn is_sharing_violation(err: &io::Error) -> bool {
    #[cfg(windows)]
    {
        windows::is_sharing_violation(err)
    }
    #[cfg(not(windows))]
    {
        let _ = err;
        false
    }
}

/// Mempertahankan `mtime`, `atime`, permission, dan (bila didukung) xattr dari `src` ke `dst`.
pub fn preserve_attributes(src: &Path, dst: &Path) -> Vec<String> {
    #[cfg(unix)]
    {
        unix::preserve_attributes(src, dst)
    }
    #[cfg(windows)]
    {
        windows::preserve_attributes(src, dst)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (src, dst);
        Vec::new()
    }
}

/// Mengubah `Path` menjadi representasi byte lossless untuk disimpan sebagai BLOB SQLite.
///
/// - Unix: byte mentah `OsStr` (menjaga nama non-UTF-8).
/// - Windows: UTF-16 little-endian (menjaga karakter termasuk unpaired surrogate).
pub fn path_to_bytes(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes().to_vec()
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let units: Vec<u16> = path.as_os_str().encode_wide().collect();
        let mut bytes = Vec::with_capacity(units.len() * 2);
        for u in units {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        bytes
    }
    #[cfg(not(any(unix, windows)))]
    {
        path.to_string_lossy().into_owned().into_bytes()
    }
}

/// Mengubah byte BLOB SQLite kembali menjadi `PathBuf` secara lossless.
pub fn bytes_to_path(bytes: &[u8]) -> Option<PathBuf> {
    #[cfg(unix)]
    {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        Some(PathBuf::from(OsString::from_vec(bytes.to_vec())))
    }
    #[cfg(windows)]
    {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        if !bytes.len().is_multiple_of(2) {
            return None;
        }
        let mut units = Vec::with_capacity(bytes.len() / 2);
        for chunk in bytes.as_chunks::<2>().0 {
            units.push(u16::from_le_bytes(*chunk));
        }
        Some(PathBuf::from(OsString::from_wide(&units)))
    }
    #[cfg(not(any(unix, windows)))]
    {
        String::from_utf8(bytes.to_vec()).ok().map(PathBuf::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_id_roundtrip_bytes() {
        let id = FileId::new(0x0102_0304_0506_0708, 0x1112_1314_1516_1718);
        let bytes = id.to_bytes();
        assert_eq!(FileId::from_bytes(&bytes), Some(id));
        assert_eq!(FileId::from_bytes(&[0u8; 8]), None);
    }

    #[test]
    fn path_bytes_roundtrip_unicode() {
        let original = Path::new("folder/dokumen_日本_é.pdf");
        let encoded = path_to_bytes(original);
        assert_eq!(bytes_to_path(&encoded).as_deref(), Some(original));
    }
}
