//! Definisi argumen dan subcommand CLI menggunakan `clap` (T10.1–T10.3).

use std::path::PathBuf;
use std::time::Duration;

use clap::{Args, Parser, Subcommand, ValueEnum};
use sfo_core::{DateFormat, DateSource, MatchMode, ReportFormat};

/// Smart File Organizer & Duplicate Finder CLI (`sfo`).
#[derive(Debug, Parser)]
#[command(
    name = "sfo",
    version,
    about = "Merapikan file dan mencari duplikat secara lokal dan aman (default dry-run)"
)]
pub struct Cli {
    /// Direktori penyimpanan database riwayat & cache hash SQLite.
    #[arg(long, global = true, value_name = "DIR")]
    pub db_dir: Option<PathBuf>,

    /// Format keluaran laporan.
    #[arg(long, global = true, value_enum, default_value_t = OutputFormat::Text)]
    pub format: OutputFormat,

    #[command(subcommand)]
    pub command: Commands,
}

/// Format output CLI (T10.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    Text,
    Json,
    Csv,
}

impl OutputFormat {
    pub fn to_report_format(self) -> Option<ReportFormat> {
        match self {
            Self::Text => None,
            Self::Json => Some(ReportFormat::Json),
            Self::Csv => Some(ReportFormat::Csv),
        }
    }
}

/// Argumen pemindaian bersama.
#[derive(Debug, Clone, Args)]
pub struct ScanArgs {
    /// Satu atau beberapa folder sumber yang akan dipindai.
    #[arg(required = true, num_args = 1.., value_name = "FOLDER")]
    pub roots: Vec<PathBuf>,

    /// Batas ukuran minimum berkas (contoh: 1MB, 1KB, 0). Default: 1MB.
    #[arg(long, default_value = "1MB", value_parser = parse_byte_size)]
    pub min_size: u64,

    /// Pola pengecualian bergaya .gitignore (dapat diulang).
    #[arg(short = 'e', long = "exclude", value_name = "PATTERN")]
    pub exclude: Vec<String>,

    /// Filter ekstensi berkas yang diizinkan (dapat diulang).
    #[arg(long = "ext", value_name = "EXT")]
    pub extensions: Vec<String>,

    /// Jangan memindai sub-folder secara rekursif.
    #[arg(long)]
    pub no_subfolders: bool,

    /// Ikuti symlink (default: tidak diikuti).
    #[arg(long)]
    pub follow_symlinks: bool,
}

/// Mode pencocokan duplikat CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliMatchMode {
    Content,
    NameAndContent,
}

impl From<CliMatchMode> for MatchMode {
    fn from(value: CliMatchMode) -> Self {
        match value {
            CliMatchMode::Content => Self::ContentOnly,
            CliMatchMode::NameAndContent => Self::NameAndContent,
        }
    }
}

/// Sumber tanggal organizer CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliDateSource {
    Mtime,
    Created,
    Exif,
}

impl From<CliDateSource> for DateSource {
    fn from(value: CliDateSource) -> Self {
        match value {
            CliDateSource::Mtime => Self::Modified,
            CliDateSource::Created => Self::Created,
            CliDateSource::Exif => Self::Exif,
        }
    }
}

/// Format sub-folder tanggal organizer CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliDateFormat {
    Ym,
    Ymd,
}

impl From<CliDateFormat> for DateFormat {
    fn from(value: CliDateFormat) -> Self {
        match value {
            CliDateFormat::Ym => Self::YearMonth,
            CliDateFormat::Ymd => Self::YearMonthDay,
        }
    }
}

/// Subcommand resmi `sfo` (T10.1).
#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Memindai folder (opsional disertai deteksi duplikat `--dedupe`).
    Scan {
        #[command(flatten)]
        scan: ScanArgs,

        /// Sekaligus menjalankan deteksi duplikat setelah scan.
        #[arg(long)]
        dedupe: bool,

        /// Mode pencocokan saat `--dedupe` aktif.
        #[arg(long, value_enum, default_value_t = CliMatchMode::Content)]
        match_mode: CliMatchMode,

        /// Folder prioritas untuk pemilihan master (dapat diulang).
        #[arg(long = "priority", value_name = "DIR")]
        priority_folders: Vec<PathBuf>,
    },

    /// Merapikan berkas ke folder tujuan (default dry-run; gunakan `--execute` untuk mengeksekusi).
    Organize {
        #[command(flatten)]
        scan: ScanArgs,

        /// Folder tujuan hasil pengelompokan.
        #[arg(long, value_name = "DIR")]
        target: PathBuf,

        /// Nonaktifkan pengelompokan berdasarkan kategori jenis berkas.
        #[arg(long)]
        no_category: bool,

        /// Nonaktifkan pengelompokan berdasarkan tanggal.
        #[arg(long)]
        no_date: bool,

        /// Sumber tanggal yang dipakai.
        #[arg(long, value_enum, default_value_t = CliDateSource::Mtime)]
        date_source: CliDateSource,

        /// Format tanggal (`ym` = YYYY/MM, `ymd` = YYYY/MM/DD).
        #[arg(long, value_enum, default_value_t = CliDateFormat::Ym)]
        date_format: CliDateFormat,

        /// Template path kustom, mis. `{category}/{year}/{name}`.
        #[arg(long)]
        template: Option<String>,

        /// Pola regex opsional untuk pencocokan nama berkas (T3.10).
        #[arg(long, requires = "regex_target")]
        regex_pattern: Option<String>,

        /// Template tujuan bila `--regex-pattern` cocok (mendukung `$1`, `{name}`, dll.).
        #[arg(long, requires = "regex_pattern")]
        regex_target: Option<String>,

        /// Muat aturan dari profile tersimpan di SQLite.
        #[arg(long)]
        profile: Option<String>,

        /// Eksekusi pemindahan nyata (tanpa flag ini, hanya dry-run).
        #[arg(long)]
        execute: bool,

        /// Konfirmasi eksplisit bila batch melebihi 500 berkas.
        #[arg(long)]
        ack_large: bool,
    },

    /// Menemukan berkas duplikat (dan opsional memindah duplikat ke Trash dengan `--trash --execute`).
    Dedupe {
        #[command(flatten)]
        scan: ScanArgs,

        /// Mode pencocokan duplikat.
        #[arg(long, value_enum, default_value_t = CliMatchMode::Content)]
        match_mode: CliMatchMode,

        /// Folder prioritas untuk master (dapat diulang).
        #[arg(long = "priority", value_name = "DIR")]
        priority_folders: Vec<PathBuf>,

        /// Folder yang dihindari sebagai master (dapat diulang).
        #[arg(long = "deprioritize", value_name = "DIR")]
        deprioritized_folders: Vec<PathBuf>,

        /// Pola nama berkas yang diprioritaskan sebagai master.
        #[arg(long = "prefer-name", value_name = "PATTERN")]
        preferred_names: Vec<String>,

        /// Pola nama berkas yang dihindari sebagai master.
        #[arg(long = "avoid-name", value_name = "PATTERN")]
        avoid_names: Vec<String>,

        /// Gunakan waktu pembuatan (`created`) sebelum `mtime` saat memilih master.
        #[arg(long)]
        use_created_time: bool,

        /// Tandai salinan non-master/non-hardlink untuk dipindahkan ke Trash.
        #[arg(long)]
        trash: bool,

        /// Eksekusi pemindahan ke Trash nyata (tanpa flag ini, hanya dry-run).
        #[arg(long)]
        execute: bool,

        /// Konfirmasi eksplisit bila berkas yang di-Trash melebihi 500 berkas.
        #[arg(long)]
        ack_large: bool,
    },

    /// Membatalkan operasi satu batch berdasarkan ID (default dry-run; gunakan `--execute` untuk mengeksekusi).
    Undo {
        /// ID batch yang ingin dibatalkan.
        batch_id: i64,

        /// Eksekusi undo nyata (tanpa flag ini, hanya simulasi dry-run).
        #[arg(long)]
        execute: bool,
    },

    /// Menampilkan atau membersihkan riwayat operasi di SQLite.
    History {
        /// Tampilkan detail operasi untuk batch tertentu.
        #[arg(long, value_name = "ID")]
        batch: Option<i64>,

        /// Tampilkan hanya operasi berstatus `Pending` (deteksi crash).
        #[arg(long)]
        pending: bool,

        /// Hapus seluruh riwayat batch dan operasi (memerlukan `--execute`).
        #[arg(long)]
        clear: bool,

        /// Eksekusi penghapusan riwayat nyata.
        #[arg(long)]
        execute: bool,
    },

    /// Mengelola penjadwalan scan rutin (cron di Unix, Task Scheduler di Windows).
    Schedule {
        #[command(subcommand)]
        action: ScheduleAction,
    },

    /// Memantau folder secara real-time dengan debounce dan profile yang disetujui (default dry-run).
    Watch {
        /// Folder yang dipantau secara real-time.
        #[arg(required = true, num_args = 1.., value_name = "FOLDER")]
        dirs: Vec<PathBuf>,

        /// Folder tujuan auto-organize.
        #[arg(long, value_name = "DIR")]
        target: PathBuf,

        /// Nama profile tersimpan di SQLite yang akan digunakan.
        #[arg(long, value_name = "NAME")]
        profile: String,

        /// Persetujuan eksplisit pengguna bahwa profile ini boleh berjalan otomatis (T11.3).
        #[arg(long)]
        approve_profile: bool,

        /// Lama debounce dalam milidetik setelah event tulis terakhir (default: 2000 ms).
        #[arg(long, default_value_t = 2000)]
        debounce_ms: u64,

        /// Batas ukuran minimum berkas (default: 1MB).
        #[arg(long, default_value = "1MB", value_parser = parse_byte_size)]
        min_size: u64,

        /// Eksekusi pemindahan nyata (tanpa flag ini, watcher hanya berjalan dalam mode dry-run).
        #[arg(long)]
        execute: bool,
    },
}

/// Sub-aksi penjadwalan scan rutin (T11.1).
#[derive(Debug, Subcommand)]
pub enum ScheduleAction {
    /// Memasang jadwal scan rutin (tanpa `--execute`, hanya menampilkan pratinjau konfigurasi).
    Install {
        /// Nama unik tugas jadwal.
        #[arg(long)]
        name: String,

        /// Folder yang dipindai terjadwal.
        #[arg(long, required = true, num_args = 1..)]
        roots: Vec<PathBuf>,

        /// Frekuensi (`hourly` atau `daily`).
        #[arg(long, value_enum, default_value_t = CliCadence::Daily)]
        cadence: CliCadence,

        /// Jam eksekusi harian format `HH:MM` (default: `09:00`).
        #[arg(long, default_value = "09:00")]
        time: String,

        /// Batas ukuran minimum berkas (default: 1MB).
        #[arg(long, default_value = "1MB", value_parser = parse_byte_size)]
        min_size: u64,

        /// Sertakan deteksi duplikat saat scan terjadwal.
        #[arg(long)]
        dedupe: bool,

        /// Terapkan jadwal ke cron / Task Scheduler OS.
        #[arg(long)]
        execute: bool,
    },

    /// Menghapus jadwal scan rutin berdasarkan nama.
    Uninstall {
        /// Nama tugas jadwal yang akan dihapus.
        #[arg(long)]
        name: String,

        /// Terapkan penghapusan ke cron / Task Scheduler OS.
        #[arg(long)]
        execute: bool,
    },
}

/// Pilihan frekuensi jadwal CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliCadence {
    Hourly,
    Daily,
}

/// Mengurai waktu format `HH:MM`.
pub fn parse_hh_mm(raw: &str) -> std::result::Result<(u8, u8), String> {
    let mut parts = raw.trim().split(':');
    let (Some(h_str), Some(m_str), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(format!("format waktu harus HH:MM, ditemukan '{raw}'"));
    };
    let h: u8 = h_str
        .parse()
        .map_err(|_| format!("jam tidak valid: '{h_str}'"))?;
    let m: u8 = m_str
        .parse()
        .map_err(|_| format!("menit tidak valid: '{m_str}'"))?;
    if h > 23 || m > 59 {
        return Err(format!("waktu di luar rentang 00:00–23:59: '{raw}'"));
    }
    Ok((h, m))
}

/// Konversi milidetik menjadi `Duration`.
pub fn millis_to_duration(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// Mengurai ukuran byte seperti `"1MB"`, `"512KB"`, `"0"`, atau angka byte mentah.
pub fn parse_byte_size(raw: &str) -> std::result::Result<u64, String> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return Err("ukuran tidak boleh kosong".to_owned());
    }
    let (num_part, mult) = if let Some(n) = s.strip_suffix("gb") {
        (n, 1_024 * 1_024 * 1_024)
    } else if let Some(n) = s.strip_suffix("mb") {
        (n, 1_024 * 1_024)
    } else if let Some(n) = s.strip_suffix("kb") {
        (n, 1_024)
    } else if let Some(n) = s.strip_suffix('b') {
        (n, 1)
    } else {
        (s.as_str(), 1)
    };

    let base: u64 = num_part
        .trim()
        .parse()
        .map_err(|_| format!("ukuran tidak valid: '{raw}'"))?;
    base.checked_mul(mult)
        .ok_or_else(|| format!("ukuran terlalu besar: '{raw}'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_human_and_raw_byte_sizes() {
        assert_eq!(parse_byte_size("0").unwrap(), 0);
        assert_eq!(parse_byte_size("1KB").unwrap(), 1_024);
        assert_eq!(parse_byte_size("1mb").unwrap(), 1_048_576);
        assert_eq!(parse_byte_size("2048").unwrap(), 2_048);
        assert!(parse_byte_size("abc").is_err());
    }
}
