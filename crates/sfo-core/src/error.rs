//! Tipe error terstruktur untuk `sfo-core`.

use thiserror::Error;

/// Alias hasil standar di seluruh `sfo-core`.
pub type Result<T> = std::result::Result<T, SfoError>;

/// Error utama library `sfo-core`.
#[derive(Debug, Error)]
pub enum SfoError {
    /// Kegagalan I/O sistem berkas.
    #[error("kesalahan I/O: {0}")]
    Io(#[from] std::io::Error),

    /// Operasi ditolak oleh lapisan keamanan (blacklist, path traversal, dll.).
    #[error("operasi ditolak oleh safety guard: {0}")]
    SafetyViolation(String),

    /// Konfigurasi atau input tidak valid.
    #[error("konfigurasi tidak valid: {0}")]
    InvalidConfig(String),

    /// Inisialisasi logging gagal.
    #[error("gagal menginisialisasi logging: {0}")]
    LoggingInit(String),

    /// Kesalahan database SQLite (riwayat, profile, atau hash cache).
    #[error("kesalahan database SQLite: {0}")]
    Database(#[from] rusqlite::Error),

    /// Kegagalan pembuatan thread pool paralel.
    #[error("gagal membuat thread pool: {0}")]
    ThreadPool(String),

    /// Ruang disk tujuan tidak mencukupi.
    #[error("ruang disk tidak cukup: butuh {required} byte, tersedia {available} byte")]
    InsufficientDiskSpace { required: u64, available: u64 },

    /// Berkas berubah sejak dipindai sehingga memerlukan scan ulang.
    #[error("berkas berubah sejak scan dan perlu scan ulang")]
    NeedsRescan,

    /// Kegagalan operasi Trash lintas OS.
    #[error("kesalahan Trash: {0}")]
    Trash(String),

    /// Kegagalan serialisasi atau parsing JSON.
    #[error("kesalahan serialisasi JSON: {0}")]
    Json(#[from] serde_json::Error),
}
