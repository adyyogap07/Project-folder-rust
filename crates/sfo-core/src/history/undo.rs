//! Mekanisme Undo per batch untuk membalik operasi Move, Copy, dan Trash (T4.24, T4.25).

use std::fs;
use std::path::Path;

use crate::dedup::compute_full_hash;
use crate::error::Result;
use crate::executor::move_op::move_file;
use crate::executor::retry::RetryPolicy;
use crate::executor::verify::{cleanup_tmp_file, make_sfo_tmp_path};
use crate::history::schema::{HistoryStore, OpKind, OpStatus, OperationLog};
use crate::logging::RedactedPath;
use crate::platform::{get_file_id, preserve_attributes};
use crate::safety::SafetyPolicy;

/// Detail satu kegagalan saat menjalankan undo batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoFailure {
    pub operation_id: i64,
    pub path: std::path::PathBuf,
    pub reason: String,
}

/// Ringkasan hasil eksekusi undo untuk satu batch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UndoSummary {
    pub batch_id: i64,
    pub total_candidates: usize,
    pub undone: usize,
    pub skipped: usize,
    pub failed: usize,
    pub failures: Vec<UndoFailure>,
}

/// Membalik seluruh operasi `Done` dalam satu `batch_id` secara best-effort (urutan terbalik).
///
/// - Untuk `Move`/`Copy`: memvalidasi blacklist, memastikan tujuan hasil masih ada,
///   memastikan lokasi asal belum terisi (cek konflik sebelum undo), lalu memindahkan kembali.
/// - Untuk `Trash`: memulihkan dari Recycle Bin / Freedesktop Trash bila platform mendukung (T4.25).
pub fn undo_batch(
    history: &HistoryStore,
    batch_id: i64,
    safety: &SafetyPolicy,
    retry: &RetryPolicy,
) -> Result<UndoSummary> {
    let mut ops = history.get_batch_operations(batch_id)?;
    // Balik urutan agar operasi terakhir di-undo terlebih dahulu.
    ops.reverse();

    let mut summary = UndoSummary {
        batch_id,
        ..UndoSummary::default()
    };

    for op in ops {
        if op.status != OpStatus::Done {
            summary.skipped += 1;
            continue;
        }
        summary.total_candidates += 1;

        match undo_single_op(&op, safety, retry) {
            Ok(()) => {
                history.mark_op_undone(op.id)?;
                summary.undone += 1;
            }
            Err(reason) => {
                tracing::warn!(
                    op_id = op.id,
                    path = %RedactedPath(&op.from),
                    reason = %reason,
                    "undo operasi gagal"
                );
                summary.failed += 1;
                summary.failures.push(UndoFailure {
                    operation_id: op.id,
                    path: op.from,
                    reason,
                });
            }
        }
    }

    tracing::info!(
        batch_id = summary.batch_id,
        undone = summary.undone,
        failed = summary.failed,
        skipped = summary.skipped,
        "undo batch selesai"
    );

    Ok(summary)
}

fn undo_single_op(
    op: &OperationLog,
    safety: &SafetyPolicy,
    retry: &RetryPolicy,
) -> std::result::Result<(), String> {
    match op.op {
        OpKind::Move | OpKind::Copy => {
            let Some(current_dst) = op.to.as_deref() else {
                return Err("catatan operasi tidak memiliki path tujuan".to_owned());
            };
            undo_move_like(op.op, &op.from, current_dst, safety, retry)
        }
        OpKind::Trash => undo_trash(&op.from, safety),
        OpKind::Link => {
            let Some(master_path) = op.to.as_deref() else {
                return Err("catatan hardlink tidak memiliki path master".to_owned());
            };
            undo_hardlink(&op.from, master_path, safety, retry)
        }
        OpKind::Attr => Err("undo otomatis untuk jenis operasi Attr belum didukung".to_owned()),
    }
}

fn undo_move_like(
    op_kind: OpKind,
    original_src: &Path,
    current_dst: &Path,
    safety: &SafetyPolicy,
    retry: &RetryPolicy,
) -> std::result::Result<(), String> {
    // 1. Pastikan kedua path tidak menyentuh blacklist sistem.
    safety
        .blacklist
        .ensure_allowed(current_dst)
        .map_err(|e| e.to_string())?;
    safety
        .blacklist
        .ensure_allowed(original_src)
        .map_err(|e| e.to_string())?;

    // 2. Pastikan berkas di lokasi tujuan hasil masih ada.
    if !current_dst.exists() {
        return Err("berkas tujuan tidak ditemukan untuk dikembalikan".to_owned());
    }

    // 3. Cek konflik sebelum undo: jangan pernah menimpa berkas yang ada di lokasi asal (T4.24).
    if original_src.exists() {
        return Err(
            "konflik undo: sudah ada berkas di lokasi asal, undo dibatalkan agar tidak menimpa"
                .to_owned(),
        );
    }

    // 4. Kembalikan berkas ke lokasi asal (untuk `Copy`, salin ulang atau pindahkan;
    //    untuk `Move`, pindahkan kembali dan bersihkan folder kosong bila aman).
    match op_kind {
        OpKind::Move => {
            let old_parent = current_dst.parent();
            move_file(current_dst, original_src, retry).map_err(|e| e.to_string())?;
            if let Some(dir) = old_parent {
                // `remove_dir` bersifat non-rekursif: hanya berhasil jika direktori benar-benar kosong.
                let _ = std::fs::remove_dir(dir);
            }
            Ok(())
        }
        OpKind::Copy => {
            move_file(current_dst, original_src, retry).map_err(|e| e.to_string())?;
            Ok(())
        }
        _ => Ok(()),
    }
}

fn undo_trash(original_src: &Path, safety: &SafetyPolicy) -> std::result::Result<(), String> {
    safety
        .blacklist
        .ensure_allowed(original_src)
        .map_err(|e| e.to_string())?;

    if original_src.exists() {
        return Err(
            "konflik undo: sudah ada berkas di lokasi asal sebelum pemulihan dari Trash".to_owned(),
        );
    }

    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        let items = trash::os_limited::list()
            .map_err(|e| format!("gagal membaca daftar Recycle Bin/Trash: {e}"))?;

        let matching = items
            .into_iter()
            .filter(|item| item.original_path() == original_src)
            .max_by_key(|item| item.time_deleted);

        let Some(target_item) = matching else {
            return Err("item tidak ditemukan di Recycle Bin/Trash".to_owned());
        };

        trash::os_limited::restore_all([target_item])
            .map_err(|e| format!("gagal memulihkan berkas dari Trash: {e}"))?;
        Ok(())
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Err("pemulihan otomatis dari Trash tidak didukung pada platform ini; silakan pulihkan manual dari Trash".to_owned())
    }
}

fn undo_hardlink(
    link_path: &Path,
    master_path: &Path,
    safety: &SafetyPolicy,
    retry: &RetryPolicy,
) -> std::result::Result<(), String> {
    safety
        .blacklist
        .ensure_allowed(link_path)
        .map_err(|e| e.to_string())?;
    safety
        .blacklist
        .ensure_allowed(master_path)
        .map_err(|e| e.to_string())?;

    if !link_path.exists() || !master_path.exists() {
        return Err("berkas hardlink atau master tidak ditemukan untuk dipisahkan".to_owned());
    }

    let id_link = get_file_id(link_path).map_err(|e| e.to_string())?;
    let id_master = get_file_id(master_path).map_err(|e| e.to_string())?;
    if id_link != id_master {
        return Err("konflik undo: berkas tidak lagi berbagi FileId dengan master".to_owned());
    }

    // Salin master ke berkas independen `.sfo-tmp`, verifikasi BLAKE3, lalu tukar dengan hardlink.
    let copy_tmp = make_sfo_tmp_path(link_path);
    if let Err(err) = fs::copy(master_path, &copy_tmp) {
        let _ = cleanup_tmp_file(&copy_tmp);
        return Err(err.to_string());
    }

    let h_master = compute_full_hash(master_path).map_err(|e| e.to_string())?;
    let h_copy = compute_full_hash(&copy_tmp).map_err(|e| e.to_string())?;
    if h_master != h_copy {
        let _ = cleanup_tmp_file(&copy_tmp);
        return Err("verifikasi hash saat memisahkan hardlink gagal".to_owned());
    }
    let _ = preserve_attributes(master_path, &copy_tmp);

    let old_link_tmp = make_sfo_tmp_path(link_path);
    if let Err(err) = retry.run(|| fs::rename(link_path, &old_link_tmp)) {
        let _ = cleanup_tmp_file(&copy_tmp);
        return Err(err.to_string());
    }
    if let Err(err) = retry.run(|| fs::rename(&copy_tmp, link_path)) {
        let _ = fs::rename(&old_link_tmp, link_path);
        let _ = cleanup_tmp_file(&copy_tmp);
        return Err(err.to_string());
    }
    let _ = cleanup_tmp_file(&old_link_tmp);
    Ok(())
}
