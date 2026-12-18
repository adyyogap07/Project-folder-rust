//! Copy-verify-delete lintas volume yang aman (T4.9, T4.10, T4.11, T4.17).
//!
//! Urutan eksekusi lintas volume:
//! 1. Cek ruang disk cukup pada tujuan (`check_disk_space`).
//! 2. Copy streaming ke berkas sementara `.sfo-tmp` sembari menghitung hash BLAKE3 sumber.
//! 3. Hitung ulang hash BLAKE3 dari berkas `.sfo-tmp` di disk untuk memverifikasi kecocokan.
//! 4. Salin atribut (`mtime`, permission, xattr) ke `.sfo-tmp`.
//! 5. `rename` `.sfo-tmp` ke path tujuan final (tanpa menimpa berkas yang sudah ada).
//! 6. Hapus berkas sumber hanya setelah tujuan terverifikasi dan berada di tempat.
//!
//! Jika gagal di tahap mana pun, `.sfo-tmp` selalu dibersihkan dan sumber tetap utuh.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::dedup::compute_full_hash;
use crate::error::{Result, SfoError};
use crate::executor::retry::RetryPolicy;
use crate::logging::RedactedPath;
use crate::platform::preserve_attributes;
use crate::safety::check_disk_space;

/// Akhiran wajib untuk berkas sementara milik aplikasi.
pub const SFO_TMP_SUFFIX: &str = ".sfo-tmp";
/// Ukuran buffer streaming (64 KB).
const COPY_BUF_SIZE: usize = 64 * 1024;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Memeriksa apakah path merupakan berkas sementara `.sfo-tmp` milik aplikasi (T4.17).
pub fn is_sfo_tmp_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name.starts_with('.') && name.ends_with(SFO_TMP_SUFFIX))
}

/// Menghasilkan path berkas `.sfo-tmp` unik di direktori yang sama dengan `target`.
pub fn make_sfo_tmp_path(target: &Path) -> PathBuf {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let pid = std::process::id();
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".sfo-{pid}-{seq}{SFO_TMP_SUFFIX}"))
}

/// Menghapus berkas sementara `.sfo-tmp` milik aplikasi (satu-satunya pemanggil `fs::remove_file`).
pub fn cleanup_tmp_file(path: &Path) -> Result<()> {
    if !is_sfo_tmp_file(path) {
        return Err(SfoError::SafetyViolation(
            "remove_file hanya diizinkan untuk berkas .sfo-tmp milik aplikasi".to_owned(),
        ));
    }

    if !path.exists() {
        return Ok(());
    }

    // Jika berkas tujuan sementara telanjur diberi flag readonly (Windows/Unix), bersihkan dulu
    // sebelum menghapus berkas sementara.
    if let Ok(meta) = fs::symlink_metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
    }

    fs::remove_file(path)?;
    Ok(())
}

/// Menjalankan copy → verifikasi hash BLAKE3 → salin atribut → rename → hapus sumber (T4.9–T4.11).
///
/// Mengembalikan daftar peringatan atribut yang tidak didukung platform.
pub fn copy_verify_replace(src: &Path, dst: &Path, retry: &RetryPolicy) -> Result<Vec<String>> {
    if dst.exists() {
        return Err(SfoError::SafetyViolation(format!(
            "berkas tujuan '{}' sudah ada; penimpaan dilarang",
            RedactedPath(dst)
        )));
    }

    let src_meta = fs::metadata(src)?;
    let src_size = src_meta.len();

    if let Some(dst_parent) = dst.parent() {
        if !dst_parent.as_os_str().is_empty() {
            fs::create_dir_all(dst_parent)?;
        }
    }

    // Pastikan ruang disk cukup sebelum mulai menulis `.sfo-tmp` (T4.5).
    check_disk_space(dst, src_size)?;

    let tmp_dst = make_sfo_tmp_path(dst);

    // Gunakan guard RAII agar `.sfo-tmp` otomatis dibersihkan bila gagal di tahap mana pun (T4.11).
    let mut tmp_guard = TmpFileGuard::new(tmp_dst.clone());

    // Tahap 1: Copy streaming dari `src` ke `tmp_dst` sembari menghitung hash sumber.
    let src_hash = stream_copy_and_hash(src, &tmp_dst)?;

    // Tahap 2: Verifikasi BLAKE3 dengan membaca ulang `tmp_dst` dari disk (T4.10).
    let dst_hash = compute_full_hash(&tmp_dst)?;
    if src_hash != dst_hash {
        return Err(SfoError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            "verifikasi hash BLAKE3 gagal: hash tujuan tidak cocok dengan sumber",
        )));
    }

    // Tahap 3: Salin atribut dari `src` ke `tmp_dst` (T4.15).
    let warnings = preserve_attributes(src, &tmp_dst);

    // Tahap 4: Rename `tmp_dst` ke path tujuan final `dst`.
    if dst.exists() {
        return Err(SfoError::SafetyViolation(format!(
            "berkas tujuan '{}' muncul saat proses copy berlangsung",
            RedactedPath(dst)
        )));
    }
    retry.run(|| fs::rename(&tmp_dst, dst))?;
    // Rename berhasil, `.sfo-tmp` sudah berpindah menjadi `dst` sehingga guard tidak perlu menghapusnya.
    tmp_guard.disarm();

    // Tahap 5: Hapus sumber setelah `dst` terverifikasi dan aman di tempat (T4.10, T4.17).
    // Pindahkan `src` ke nama `.sfo-tmp` lokal agar hanya `.sfo-tmp` yang dihapus dengan `remove_file`.
    let src_tmp = make_sfo_tmp_path(src);
    if let Err(err) = retry.run(|| fs::rename(src, &src_tmp)) {
        return Err(SfoError::Io(err));
    }

    if let Err(err) = retry.run(|| cleanup_tmp_file(&src_tmp).map_err(sfo_to_io_error)) {
        // Jika penghapusan berkas sumber gagal (misal lock), pulihkan nama sumber asli agar tetap utuh.
        let _ = fs::rename(&src_tmp, src);
        return Err(SfoError::Io(err));
    }

    Ok(warnings)
}

fn stream_copy_and_hash(src: &Path, tmp_dst: &Path) -> Result<[u8; 32]> {
    let mut reader = File::open(src)?;
    let mut writer = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(tmp_dst)?;

    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; COPY_BUF_SIZE];

    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        writer.write_all(&buf[..n])?;
    }

    writer.flush()?;
    writer.sync_all()?;
    Ok(*hasher.finalize().as_bytes())
}

fn sfo_to_io_error(err: SfoError) -> io::Error {
    match err {
        SfoError::Io(e) => e,
        other => io::Error::other(other.to_string()),
    }
}

struct TmpFileGuard {
    path: Option<PathBuf>,
}

impl TmpFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for TmpFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            if let Err(err) = cleanup_tmp_file(&path) {
                tracing::warn!(
                    path = %RedactedPath(&path),
                    error = %err,
                    "gagal membersihkan berkas sementara .sfo-tmp"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_refuses_non_sfo_tmp_files() {
        let dir = tempfile::TempDir::new().unwrap();
        let user_file = dir.path().join("penting.txt");
        fs::write(&user_file, b"jangan hapus").unwrap();

        let err = cleanup_tmp_file(&user_file).unwrap_err();
        assert!(matches!(err, SfoError::SafetyViolation(_)));
        assert!(user_file.exists());
    }

    #[test]
    fn copy_verify_replace_moves_content_and_leaves_no_tmp() {
        let dir = tempfile::TempDir::new().unwrap();
        let src = dir.path().join("src/data.bin");
        let dst = dir.path().join("dst/data.bin");
        fs::create_dir_all(src.parent().unwrap()).unwrap();
        let payload = vec![0x7Eu8; 10_000];
        fs::write(&src, &payload).unwrap();

        let warnings = copy_verify_replace(&src, &dst, &RetryPolicy::default()).unwrap();
        let _ = warnings;

        assert!(!src.exists());
        assert_eq!(fs::read(&dst).unwrap(), payload);

        // Pastikan tidak ada residu .sfo-tmp di folder sumber maupun tujuan.
        for folder in [src.parent().unwrap(), dst.parent().unwrap()] {
            for entry in fs::read_dir(folder).unwrap() {
                let name = entry.unwrap().file_name().to_string_lossy().into_owned();
                assert!(
                    !name.ends_with(SFO_TMP_SUFFIX),
                    "residu tmp tertinggal: {name}"
                );
            }
        }
    }
}
