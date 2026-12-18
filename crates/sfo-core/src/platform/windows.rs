//! Implementasi platform Windows.

use std::fs::{self, FileTimes, OpenOptions};
use std::io;
use std::mem::MaybeUninit;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, Prefix};

use windows_sys::Win32::Foundation::{
    ERROR_LOCK_VIOLATION, ERROR_NOT_SAME_DEVICE, ERROR_SHARING_VIOLATION,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
};

use super::{FileId, StorageKind};

/// Konstanta Win32 `DRIVE_REMOVABLE`.
const DRIVE_REMOVABLE: u32 = 2;
/// Konstanta Win32 `DRIVE_REMOTE`.
const DRIVE_REMOTE: u32 = 4;

/// Mengambil `(volume_serial, file_index)` melalui `GetFileInformationByHandle`.
#[allow(unsafe_code)]
pub fn get_file_id(path: &Path) -> io::Result<FileId> {
    let file = OpenOptions::new().read(true).open(path)?;
    let handle = file.as_raw_handle();
    let mut info = MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::zeroed();

    // SAFETY: `handle` adalah handle berkas valid selama `file` masih hidup,
    // dan `info.as_mut_ptr()` menunjuk ke buffer `BY_HANDLE_FILE_INFORMATION` yang valid.
    let ok = unsafe { GetFileInformationByHandle(handle, info.as_mut_ptr()) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }

    // SAFETY: `GetFileInformationByHandle` mengembalikan non-zero, sehingga `info` terinisialisasi.
    let info = unsafe { info.assume_init() };
    let file_index = ((u64::from(info.nFileIndexHigh)) << 32) | u64::from(info.nFileIndexLow);
    Ok(FileId::new(
        u64::from(info.dwVolumeSerialNumber),
        file_index,
    ))
}

/// Mendeteksi path jaringan (UNC / mapped network drive) atau drive USB/removable di Windows.
#[allow(unsafe_code)]
pub fn detect_storage_kind(path: &Path) -> StorageKind {
    // 1. Cek prefix UNC (\\server\share atau \\?\UNC\server\share).
    if let Some(Component::Prefix(prefix_comp)) = path.components().next() {
        match prefix_comp.kind() {
            Prefix::UNC(_, _) | Prefix::VerbatimUNC(_, _) => return StorageKind::Network,
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                let root = format!("{}:\\", char::from(letter));
                let wide: Vec<u16> = std::ffi::OsStr::new(&root)
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();

                // SAFETY: `wide` adalah string UTF-16 null-terminated yang valid.
                let drive_type = unsafe { GetDriveTypeW(wide.as_ptr()) };
                return match drive_type {
                    DRIVE_REMOTE => StorageKind::Network,
                    DRIVE_REMOVABLE => StorageKind::Removable,
                    _ => StorageKind::Local,
                };
            }
            _ => {}
        }
    }

    // 2. Fallback untuk path mentah diawali `\\` (mis. input belum dinormalisasi).
    let raw = path.to_string_lossy();
    if raw.starts_with(r"\\") && !raw.starts_with(r"\\?\") {
        return StorageKind::Network;
    }

    StorageKind::Local
}

/// Memeriksa apakah error `io::Error` menandakan perpindahan lintas drive (`ERROR_NOT_SAME_DEVICE`).
pub fn is_cross_device_error(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::CrossesDevices
        || err.raw_os_error() == Some(ERROR_NOT_SAME_DEVICE as i32)
}

/// Memeriksa apakah error `io::Error` menandakan berkas sedang dikunci proses lain.
pub fn is_sharing_violation(err: &io::Error) -> bool {
    matches!(
        err.raw_os_error(),
        Some(code) if code == ERROR_SHARING_VIOLATION as i32 || code == ERROR_LOCK_VIOLATION as i32
    )
}

/// Menyalin atribut berkas (atime, mtime, serta flag readonly bila berlaku) ke `dst`.
pub fn preserve_attributes(src: &Path, dst: &Path) -> Vec<String> {
    let mut warnings = Vec::new();

    let meta = match fs::metadata(src) {
        Ok(m) => m,
        Err(err) => {
            warnings.push(format!("gagal membaca metadata atribut sumber: {err}"));
            return warnings;
        }
    };

    let mut times = FileTimes::new();
    if let Ok(accessed) = meta.accessed() {
        times = times.set_accessed(accessed);
    }
    if let Ok(modified) = meta.modified() {
        times = times.set_modified(modified);
    }
    if let Err(err) = OpenOptions::new()
        .write(true)
        .open(dst)
        .and_then(|f| f.set_times(times))
    {
        warnings.push(format!("gagal mempertahankan mtime/atime: {err}"));
    }

    if let Err(err) = fs::set_permissions(dst, meta.permissions()) {
        warnings.push(format!(
            "gagal mempertahankan atribut permission/readonly: {err}"
        ));
    }

    warnings
}
