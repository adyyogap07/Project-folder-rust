//! Tipe progress dan event pemindaian yang dikirim melalui `crossbeam-channel`.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::safety::StorageWarning;

/// Cuplikan progres pemindaian saat ini.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanProgress {
    /// Jumlah berkas yang lolos filter dan tercatat.
    pub files_scanned: u64,
    /// Total ukuran berkas yang lolos filter (dalam byte).
    pub total_bytes: u64,
    /// Kecepatan rata-rata pemindaian dalam berkas per detik.
    pub files_per_sec: f64,
    /// Jumlah entri yang dilewati karena error izin, symlink loop, atau kegagalan I/O.
    pub skipped_errors: u64,
    /// Menandakan apakah pemindaian sudah selesai.
    pub finished: bool,
    /// Menandakan apakah pemindaian dihentikan oleh pengguna (cancel).
    pub cancelled: bool,
}

impl ScanProgress {
    /// Menghitung kecepatan berkas per detik secara aman tanpa pembagian nol.
    pub fn compute_rate(files_scanned: u64, elapsed: Duration) -> f64 {
        let secs = elapsed.as_secs_f64();
        if secs <= f64::EPSILON {
            0.0
        } else {
            files_scanned as f64 / secs
        }
    }
}

/// Ringkasan akhir hasil pemindaian.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanSummary {
    /// Total berkas yang lolos filter.
    pub files_scanned: u64,
    /// Total ukuran berkas (byte).
    pub total_bytes: u64,
    /// Jumlah entri yang gagal dibaca dan dilewati tanpa crash.
    pub skipped_errors: u64,
    /// Kecepatan rata-rata berkas per detik.
    pub files_per_sec: f64,
    /// Total durasi pemindaian dalam milidetik.
    pub elapsed_ms: u64,
    /// `true` jika pemindaian dibatalkan pengguna.
    pub cancelled: bool,
}

/// Event yang dikirim dari thread scanner ke UI/pemanggil melalui `crossbeam-channel`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ScanEvent {
    /// Peringatan penyimpanan (jaringan SMB/NFS atau media USB).
    Warning(StorageWarning),
    /// Pembaruan progres berkala.
    Progress(ScanProgress),
    /// Ringkasan akhir saat pemindaian selesai atau dibatalkan.
    Finished(ScanSummary),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_rate_handles_zero_duration() {
        assert_eq!(ScanProgress::compute_rate(100, Duration::ZERO), 0.0);
        let rate = ScanProgress::compute_rate(500, Duration::from_secs(2));
        assert!((rate - 250.0).abs() < 0.001);
    }
}
