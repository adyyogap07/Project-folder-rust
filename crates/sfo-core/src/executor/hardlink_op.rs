//! Penggantian duplikat dengan hardlink setelah verifikasi hash penuh (T4.16).

use std::fs;

use crate::dedup::compute_full_hash;
use crate::error::{Result, SfoError};
use crate::executor::retry::RetryPolicy;
use crate::executor::verify::{cleanup_tmp_file, make_sfo_tmp_path};
use crate::model::FileEntry;
use crate::safety::verify_file_unchanged;

/// Pasangan master dan duplikat yang akan diganti dengan hardlink.
#[derive(Debug, Clone)]
pub struct HardlinkReplacement {
    pub master: FileEntry,
    pub duplicate: FileEntry,
    pub expected_hash: [u8; 32],
}

/// Mengganti berkas `duplicate` dengan hardlink menuju `master` setelah memverifikasi
/// kesegaran berkas dan kecocokan hash penuh BLAKE3 pada keduanya (T4.16).
///
/// Jika pembuatan hardlink gagal (misalnya lintas volume), berkas `duplicate` asli
/// dipulihkan seutuhnya.
pub fn replace_duplicate_with_hardlink(
    master: &FileEntry,
    duplicate: &FileEntry,
    expected_hash: [u8; 32],
    retry: &RetryPolicy,
) -> Result<()> {
    if master.path == duplicate.path {
        return Err(SfoError::InvalidConfig(
            "master dan duplikat tidak boleh menunjuk ke path yang sama".to_owned(),
        ));
    }

    if master.file_id == duplicate.file_id {
        return Err(SfoError::InvalidConfig(
            "berkas sudah menjadi hardlink dari master yang sama".to_owned(),
        ));
    }

    // 1. Pastikan kedua berkas tidak berubah sejak scan (T4.6).
    verify_file_unchanged(master)?;
    verify_file_unchanged(duplicate)?;

    // 2. Verifikasi ulang hash penuh BLAKE3 kedua berkas sebelum mengganti (T4.16).
    let master_hash = compute_full_hash(&master.path)?;
    let dup_hash = compute_full_hash(&duplicate.path)?;
    if master_hash != expected_hash || dup_hash != expected_hash {
        return Err(SfoError::SafetyViolation(
            "verifikasi hash penuh BLAKE3 tidak cocok; penggantian hardlink dibatalkan".to_owned(),
        ));
    }

    // 3. Pindahkan duplikat ke nama sementara `.sfo-tmp`, buat hardlink, lalu hapus `.sfo-tmp`
    //    agar `fs::remove_file` tetap hanya menyentuh `.sfo-tmp` milik aplikasi (T4.17).
    let backup_tmp = make_sfo_tmp_path(&duplicate.path);
    retry.run(|| fs::rename(&duplicate.path, &backup_tmp))?;

    if let Err(err) = retry.run(|| fs::hard_link(&master.path, &duplicate.path)) {
        // Pulihkan duplikat asli jika hardlink gagal (mis. lintas drive).
        let _ = fs::rename(&backup_tmp, &duplicate.path);
        return Err(SfoError::Io(err));
    }

    if let Err(err) = retry.run(|| cleanup_tmp_file(&backup_tmp).map_err(sfo_to_io)) {
        tracing::warn!(error = %err, "hardlink berhasil dibuat, namun pembersihan .sfo-tmp gagal");
    }

    Ok(())
}

fn sfo_to_io(err: SfoError) -> std::io::Error {
    match err {
        SfoError::Io(e) => e,
        other => std::io::Error::other(other.to_string()),
    }
}
