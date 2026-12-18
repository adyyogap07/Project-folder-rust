//! Pemetaan ekstensi ke kategori berkas yang dapat dikonfigurasi (T3.1).

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::model::FileKind;

/// Pemetaan ekstensi berkas ke `FileKind` beserta nama folder kategorinya.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryMap {
    /// Ekstensi huruf kecil (tanpa titik) -> kategori.
    extensions: HashMap<String, FileKind>,
    /// Nama folder untuk masing-masing kategori.
    folder_names: HashMap<FileKind, String>,
}

impl Default for CategoryMap {
    fn default() -> Self {
        let mut folder_names = HashMap::new();
        folder_names.insert(FileKind::Dokumen, "Dokumen".to_owned());
        folder_names.insert(FileKind::Gambar, "Gambar".to_owned());
        folder_names.insert(FileKind::Video, "Video".to_owned());
        folder_names.insert(FileKind::Audio, "Audio".to_owned());
        folder_names.insert(FileKind::Arsip, "Arsip".to_owned());
        folder_names.insert(FileKind::Kode, "Kode".to_owned());
        folder_names.insert(FileKind::Aplikasi, "Aplikasi".to_owned());
        folder_names.insert(FileKind::Lainnya, "Lainnya".to_owned());

        let mut map = Self {
            extensions: HashMap::new(),
            folder_names,
        };

        let defaults: &[(&str, FileKind)] = &[
            // Dokumen
            ("pdf", FileKind::Dokumen),
            ("doc", FileKind::Dokumen),
            ("docx", FileKind::Dokumen),
            ("xls", FileKind::Dokumen),
            ("xlsx", FileKind::Dokumen),
            ("ppt", FileKind::Dokumen),
            ("pptx", FileKind::Dokumen),
            ("odt", FileKind::Dokumen),
            ("ods", FileKind::Dokumen),
            ("odp", FileKind::Dokumen),
            ("txt", FileKind::Dokumen),
            ("rtf", FileKind::Dokumen),
            ("md", FileKind::Dokumen),
            ("csv", FileKind::Dokumen),
            ("epub", FileKind::Dokumen),
            // Gambar
            ("jpg", FileKind::Gambar),
            ("jpeg", FileKind::Gambar),
            ("png", FileKind::Gambar),
            ("gif", FileKind::Gambar),
            ("bmp", FileKind::Gambar),
            ("webp", FileKind::Gambar),
            ("svg", FileKind::Gambar),
            ("tiff", FileKind::Gambar),
            ("tif", FileKind::Gambar),
            ("heic", FileKind::Gambar),
            ("heif", FileKind::Gambar),
            ("raw", FileKind::Gambar),
            ("cr2", FileKind::Gambar),
            ("nef", FileKind::Gambar),
            ("arw", FileKind::Gambar),
            ("ico", FileKind::Gambar),
            ("avif", FileKind::Gambar),
            // Video
            ("mp4", FileKind::Video),
            ("mkv", FileKind::Video),
            ("avi", FileKind::Video),
            ("mov", FileKind::Video),
            ("wmv", FileKind::Video),
            ("flv", FileKind::Video),
            ("webm", FileKind::Video),
            ("m4v", FileKind::Video),
            ("mpg", FileKind::Video),
            ("mpeg", FileKind::Video),
            ("3gp", FileKind::Video),
            // Audio
            ("mp3", FileKind::Audio),
            ("wav", FileKind::Audio),
            ("flac", FileKind::Audio),
            ("aac", FileKind::Audio),
            ("ogg", FileKind::Audio),
            ("m4a", FileKind::Audio),
            ("wma", FileKind::Audio),
            ("opus", FileKind::Audio),
            ("aiff", FileKind::Audio),
            // Arsip
            ("zip", FileKind::Arsip),
            ("rar", FileKind::Arsip),
            ("7z", FileKind::Arsip),
            ("tar", FileKind::Arsip),
            ("gz", FileKind::Arsip),
            ("bz2", FileKind::Arsip),
            ("xz", FileKind::Arsip),
            ("zst", FileKind::Arsip),
            ("tgz", FileKind::Arsip),
            ("iso", FileKind::Arsip),
            // Kode
            ("rs", FileKind::Kode),
            ("py", FileKind::Kode),
            ("js", FileKind::Kode),
            ("ts", FileKind::Kode),
            ("jsx", FileKind::Kode),
            ("tsx", FileKind::Kode),
            ("c", FileKind::Kode),
            ("cpp", FileKind::Kode),
            ("h", FileKind::Kode),
            ("hpp", FileKind::Kode),
            ("go", FileKind::Kode),
            ("java", FileKind::Kode),
            ("kt", FileKind::Kode),
            ("cs", FileKind::Kode),
            ("rb", FileKind::Kode),
            ("php", FileKind::Kode),
            ("swift", FileKind::Kode),
            ("html", FileKind::Kode),
            ("css", FileKind::Kode),
            ("scss", FileKind::Kode),
            ("json", FileKind::Kode),
            ("yaml", FileKind::Kode),
            ("yml", FileKind::Kode),
            ("toml", FileKind::Kode),
            ("xml", FileKind::Kode),
            ("sql", FileKind::Kode),
            ("sh", FileKind::Kode),
            ("ps1", FileKind::Kode),
            // Aplikasi
            ("exe", FileKind::Aplikasi),
            ("msi", FileKind::Aplikasi),
            ("dmg", FileKind::Aplikasi),
            ("pkg", FileKind::Aplikasi),
            ("appimage", FileKind::Aplikasi),
            ("deb", FileKind::Aplikasi),
            ("rpm", FileKind::Aplikasi),
            ("apk", FileKind::Aplikasi),
            ("bat", FileKind::Aplikasi),
            ("cmd", FileKind::Aplikasi),
        ];

        for &(ext, kind) in defaults {
            map.extensions.insert(ext.to_owned(), kind);
        }

        map
    }
}

impl CategoryMap {
    /// Menambahkan atau menimpa pemetaan ekstensi ke kategori tertentu.
    pub fn set_extension(&mut self, ext: &str, kind: FileKind) {
        let normalized = normalize_ext(ext);
        if !normalized.is_empty() {
            self.extensions.insert(normalized, kind);
        }
    }

    /// Menghapus pemetaan ekstensi sehingga jatuh ke `FileKind::Lainnya`.
    pub fn remove_extension(&mut self, ext: &str) {
        let normalized = normalize_ext(ext);
        self.extensions.remove(&normalized);
    }

    /// Mengubah nama folder untuk suatu kategori (mis. untuk lokalisasi atau kustomisasi).
    pub fn set_folder_name(&mut self, kind: FileKind, name: impl Into<String>) {
        self.folder_names.insert(kind, name.into());
    }

    /// Menentukan kategori berkas berdasarkan path.
    pub fn classify(&self, path: &Path) -> FileKind {
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return FileKind::Lainnya;
        };
        let normalized = normalize_ext(ext);
        self.extensions
            .get(&normalized)
            .copied()
            .unwrap_or(FileKind::Lainnya)
    }

    /// Mengembalikan nama folder untuk kategori tertentu.
    pub fn folder_name(&self, kind: FileKind) -> &str {
        self.folder_names
            .get(&kind)
            .map_or_else(|| default_folder_name(kind), String::as_str)
    }
}

fn normalize_ext(ext: &str) -> String {
    ext.trim().trim_start_matches('.').to_ascii_lowercase()
}

fn default_folder_name(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Dokumen => "Dokumen",
        FileKind::Gambar => "Gambar",
        FileKind::Video => "Video",
        FileKind::Audio => "Audio",
        FileKind::Arsip => "Arsip",
        FileKind::Kode => "Kode",
        FileKind::Aplikasi => "Aplikasi",
        FileKind::Lainnya => "Lainnya",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_extension_mapping_overrides_default() {
        let mut map = CategoryMap::default();
        assert_eq!(map.classify(Path::new("data.parquet")), FileKind::Lainnya);

        map.set_extension(".PARQUET", FileKind::Dokumen);
        assert_eq!(map.classify(Path::new("data.parquet")), FileKind::Dokumen);

        map.remove_extension("parquet");
        assert_eq!(map.classify(Path::new("data.parquet")), FileKind::Lainnya);
    }
}
