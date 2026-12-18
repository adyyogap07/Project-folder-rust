//! Model data inti untuk file yang dipindai dan diproses oleh `sfo-core`.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::platform::FileId;

/// Kategori berkas dasar sesuai PRD dan DESAIN.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileKind {
    Dokumen,
    Gambar,
    Video,
    Audio,
    Arsip,
    Kode,
    Aplikasi,
    Lainnya,
}

impl FileKind {
    /// Menentukan kategori berkas dari ekstensi path (tidak peka huruf besar/kecil).
    pub fn from_path(path: &Path) -> Self {
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return Self::Lainnya;
        };
        Self::from_extension(ext)
    }

    /// Menentukan kategori berkas dari string ekstensi tanpa titik.
    pub fn from_extension(ext: &str) -> Self {
        match ext.to_ascii_lowercase().as_str() {
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp"
            | "txt" | "rtf" | "md" | "csv" | "epub" => Self::Dokumen,
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "svg" | "tiff" | "tif" | "heic"
            | "heif" | "raw" | "cr2" | "nef" | "arw" | "ico" | "avif" => Self::Gambar,
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg"
            | "3gp" => Self::Video,
            "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" | "opus" | "aiff" => Self::Audio,
            "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" | "tgz" | "iso" => {
                Self::Arsip
            }
            "rs" | "py" | "js" | "ts" | "jsx" | "tsx" | "c" | "cpp" | "h" | "hpp" | "go"
            | "java" | "kt" | "cs" | "rb" | "php" | "swift" | "html" | "css" | "scss" | "json"
            | "yaml" | "yml" | "toml" | "xml" | "sql" | "sh" | "ps1" => Self::Kode,
            "exe" | "msi" | "dmg" | "pkg" | "appimage" | "deb" | "rpm" | "apk" | "bat" | "cmd" => {
                Self::Aplikasi
            }
            _ => Self::Lainnya,
        }
    }
}

/// Representasi satu berkas hasil pemindaian.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    /// Path berkas (mendukung path non-UTF-8 karena berbasis `OsString`).
    pub path: PathBuf,
    /// Ukuran berkas dalam byte.
    pub size: u64,
    /// Waktu modifikasi terakhir.
    pub modified: SystemTime,
    /// Waktu pembuatan berkas jika didukung sistem berkas.
    pub created: Option<SystemTime>,
    /// Kategori berkas berdasarkan ekstensi.
    pub kind: FileKind,
    /// Identitas unik berkas per volume (Unix: `dev`+`ino`; Windows: volume serial + file index).
    pub file_id: FileId,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_common_extensions_case_insensitively() {
        assert_eq!(
            FileKind::from_path(Path::new("LAPORAN.PDF")),
            FileKind::Dokumen
        );
        assert_eq!(FileKind::from_path(Path::new("foto.JPG")), FileKind::Gambar);
        assert_eq!(FileKind::from_path(Path::new("clip.mkv")), FileKind::Video);
        assert_eq!(FileKind::from_path(Path::new("lagu.flac")), FileKind::Audio);
        assert_eq!(FileKind::from_path(Path::new("backup.7z")), FileKind::Arsip);
        assert_eq!(FileKind::from_path(Path::new("main.rs")), FileKind::Kode);
        assert_eq!(
            FileKind::from_path(Path::new("setup.msi")),
            FileKind::Aplikasi
        );
        assert_eq!(
            FileKind::from_path(Path::new("tanpa_ekstensi")),
            FileKind::Lainnya
        );
    }
}
