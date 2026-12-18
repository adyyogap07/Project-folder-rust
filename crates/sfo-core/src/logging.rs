//! Konfigurasi logging `tracing` yang menjaga privasi.
//!
//! Sesuai DESAIN.md bagian 11:
//! - Level default (`INFO`) hanya mencatat jumlah dan status, tanpa isi file
//!   dan tanpa path lengkap.
//! - Path lengkap hanya boleh dicatat pada level `debug`, dan tidak pernah
//!   dikirim keluar perangkat.

use std::fmt;
use std::path::Path;

use tracing_subscriber::EnvFilter;

use crate::error::{Result, SfoError};

/// Konfigurasi inisialisasi logging.
#[derive(Debug, Clone)]
pub struct LogConfig {
    /// Filter level default bila variabel lingkungan `SFO_LOG` tidak disetel.
    pub default_filter: String,
    /// Gunakan format ANSI (matikan untuk penulisan ke file log).
    pub with_ansi: bool,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            default_filter: "info".to_owned(),
            with_ansi: true,
        }
    }
}

/// Wrapper path agar log default tidak membocorkan path lengkap pengguna.
///
/// Pada tampilan default (`Display`), hanya nama file atau `<redacted>` yang
/// ditampilkan. Path lengkap hanya keluar jika dipanggil secara eksplisit
/// pada event level `debug`.
#[derive(Debug, Clone, Copy)]
pub struct RedactedPath<'a>(pub &'a Path);

impl fmt::Display for RedactedPath<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0.file_name() {
            Some(name) => write!(f, "<redacted>/{}", name.to_string_lossy()),
            None => f.write_str("<redacted>"),
        }
    }
}

/// Menginisialisasi subscriber `tracing` global.
///
/// Menggunakan variabel lingkungan `SFO_LOG` jika tersedia, atau jatuh kembali
/// ke `config.default_filter` (default: `"info"`).
pub fn init_logging(config: &LogConfig) -> Result<()> {
    let filter = EnvFilter::try_from_env("SFO_LOG")
        .or_else(|_| EnvFilter::try_new(&config.default_filter))
        .map_err(|err| SfoError::LoggingInit(err.to_string()))?;

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(config.with_ansi)
        .with_target(true)
        .try_init()
        .map_err(|err| SfoError::LoggingInit(err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_log_config_uses_info_level() {
        let cfg = LogConfig::default();
        assert_eq!(cfg.default_filter, "info");
    }

    #[test]
    fn redacted_path_hides_parent_directories() {
        let path = Path::new("/home/alice/private/secret/laporan.pdf");
        let rendered = RedactedPath(path).to_string();
        assert!(!rendered.contains("alice"));
        assert!(!rendered.contains("private"));
        assert!(!rendered.contains("secret"));
        assert_eq!(rendered, "<redacted>/laporan.pdf");
    }

    #[test]
    fn redacted_path_handles_root_or_empty() {
        let rendered = RedactedPath(Path::new("")).to_string();
        assert_eq!(rendered, "<redacted>");
    }
}
