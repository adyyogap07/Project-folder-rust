//! Implementasi platform Unix (Linux dan macOS).

use std::fs::{self, FileTimes, OpenOptions};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use super::{FileId, StorageKind};

/// Mengambil `(dev, ino)` dari metadata symlink-safe (`symlink_metadata` untuk
/// link atau `metadata` untuk target; di sini mengikuti target file biasa).
pub fn get_file_id(path: &Path) -> io::Result<FileId> {
    let meta = fs::metadata(path)?;
    Ok(FileId::new(meta.dev(), meta.ino()))
}

/// Mendeteksi path jaringan (SMB/NFS) atau media eksternal (USB) di Unix.
pub fn detect_storage_kind(path: &Path) -> StorageKind {
    // 1. Pada Linux, periksa /proc/mounts untuk mount point paling spesifik.
    #[cfg(target_os = "linux")]
    if let Some(kind) = detect_linux_mount(path) {
        return kind;
    }

    // 2. Heuristik fallback lintas Unix (termasuk macOS /Volumes dan Linux /media, /run/media).
    let path_str = path.to_string_lossy();
    if path_str.starts_with("smb://") || path_str.starts_with("nfs://") {
        return StorageKind::Network;
    }

    #[cfg(target_os = "macos")]
    {
        if path_str.starts_with("/Volumes/") {
            return StorageKind::Removable;
        }
    }

    #[cfg(target_os = "linux")]
    {
        if path_str.starts_with("/media/") || path_str.starts_with("/run/media/") {
            return StorageKind::Removable;
        }
    }

    StorageKind::Local
}

#[cfg(target_os = "linux")]
fn detect_linux_mount(path: &Path) -> Option<StorageKind> {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mounts = fs::read_to_string("/proc/mounts").ok()?;

    let mut best_match_len = 0usize;
    let mut best_fstype: Option<String> = None;
    let mut best_mountpoint: Option<String> = None;

    for line in mounts.lines() {
        let mut parts = line.split_whitespace();
        let _source = parts.next()?;
        let mount_point = parts.next()?;
        let fstype = parts.next()?;

        let unescaped_mount = mount_point.replace("\\040", " ");
        let mount_path = Path::new(&unescaped_mount);
        if canonical.starts_with(mount_path) && unescaped_mount.len() >= best_match_len {
            best_match_len = unescaped_mount.len();
            best_fstype = Some(fstype.to_ascii_lowercase());
            best_mountpoint = Some(unescaped_mount);
        }
    }

    let fstype = best_fstype?;
    if matches!(
        fstype.as_str(),
        "cifs" | "smb" | "smb3" | "smbfs" | "nfs" | "nfs4" | "fuse.sshfs" | "afpfs"
    ) {
        return Some(StorageKind::Network);
    }

    if let Some(mp) = best_mountpoint {
        if mp.starts_with("/media/") || mp.starts_with("/run/media/") {
            return Some(StorageKind::Removable);
        }
    }

    None
}

/// Memeriksa apakah error `io::Error` menandakan perpindahan lintas volume (`EXDEV`).
pub fn is_cross_device_error(err: &io::Error) -> bool {
    const EXDEV: i32 = 18;
    err.kind() == io::ErrorKind::CrossesDevices || err.raw_os_error() == Some(EXDEV)
}

/// Menyalin atribut berkas (permission, xattr bila didukung, dan atime/mtime) ke `dst`.
///
/// Mengembalikan daftar peringatan non-fatal jika ada atribut yang tidak didukung.
pub fn preserve_attributes(src: &Path, dst: &Path) -> Vec<String> {
    let mut warnings = Vec::new();

    let meta = match fs::metadata(src) {
        Ok(m) => m,
        Err(err) => {
            warnings.push(format!("gagal membaca metadata atribut sumber: {err}"));
            return warnings;
        }
    };

    if let Err(err) = fs::set_permissions(dst, meta.permissions()) {
        warnings.push(format!("gagal mempertahankan permission berkas: {err}"));
    }

    // Salin extended attributes (xattr) bila didukung oleh sistem berkas sumber & tujuan.
    match xattr::list(src) {
        Ok(attrs) => {
            for attr_name in attrs {
                match xattr::get(src, &attr_name) {
                    Ok(Some(value)) => {
                        if let Err(err) = xattr::set(dst, &attr_name, &value) {
                            warnings.push(format!(
                                "xattr '{}' tidak dapat disalin: {err}",
                                attr_name.to_string_lossy()
                            ));
                        }
                    }
                    Ok(None) => {}
                    Err(err) => warnings.push(format!(
                        "gagal membaca xattr '{}': {err}",
                        attr_name.to_string_lossy()
                    )),
                }
            }
        }
        Err(err) => {
            // Jangan spam jika filesystem memang tidak mendukung xattr (ENOTSUP / EOPNOTSUPP = 95/45).
            if err.kind() != io::ErrorKind::Unsupported {
                warnings.push(format!("xattr tidak didukung atau gagal dibaca: {err}"));
            }
        }
    }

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

    warnings
}
