//! Konfigurasi filter untuk pemindaian berkas (`ScanFilter`).

use std::collections::HashSet;
use std::path::Path;

use ignore::overrides::{Override, OverrideBuilder};
use serde::{Deserialize, Serialize};

use crate::error::{Result, SfoError};

/// Batas ukuran minimum default: 1 MB (1.048.576 byte).
pub const DEFAULT_MIN_SIZE_BYTES: u64 = 1_048_576;
/// Preset batas ukuran minimum: 1 KB (1.024 byte).
pub const MIN_SIZE_1_KB: u64 = 1_024;
/// Preset tanpa batas ukuran minimum (0 byte).
pub const MIN_SIZE_ZERO: u64 = 0;

/// Filter yang diterapkan saat memindai folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanFilter {
    /// Ukuran minimum berkas dalam byte (default: 1 MB).
    pub min_size: u64,
    /// Daftar ekstensi yang diizinkan (tanpa titik, tidak peka huruf besar/kecil).
    /// Jika kosong, semua ekstensi diterima.
    pub extensions: Vec<String>,
    /// Pola pengecualian bergaya `.gitignore` (mis. `node_modules`, `.git`, `*.tmp`).
    pub exclude_patterns: Vec<String>,
    /// Sertakan sub-folder secara rekursif (default: `true`).
    pub include_subfolders: bool,
    /// Ikuti symlink (default: `false` untuk mencegah loop dan keluar dari folder target).
    pub follow_symlinks: bool,
    /// Hormati berkas `.gitignore` di dalam folder target (default: `false`).
    pub respect_gitignore: bool,
    /// Sertakan berkas dan folder tersembunyi (default: `true`).
    pub include_hidden: bool,
}

impl Default for ScanFilter {
    fn default() -> Self {
        Self {
            min_size: DEFAULT_MIN_SIZE_BYTES,
            extensions: Vec::new(),
            exclude_patterns: Vec::new(),
            include_subfolders: true,
            follow_symlinks: false,
            respect_gitignore: false,
            include_hidden: true,
        }
    }
}

impl ScanFilter {
    /// Mengubah batas ukuran minimum dalam byte.
    pub fn with_min_size(mut self, min_size: u64) -> Self {
        self.min_size = min_size;
        self
    }

    /// Menetapkan daftar ekstensi yang diizinkan (otomatis dinormalisasi ke huruf kecil tanpa titik).
    pub fn with_extensions<I, S>(mut self, extensions: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        self.extensions = extensions
            .into_iter()
            .map(|s| {
                s.as_ref()
                    .trim()
                    .trim_start_matches('.')
                    .to_ascii_lowercase()
            })
            .filter(|s| !s.is_empty())
            .collect();
        self
    }

    /// Menetapkan pola pengecualian bergaya `.gitignore`.
    pub fn with_exclude_patterns<I, S>(mut self, patterns: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        self.exclude_patterns = patterns
            .into_iter()
            .map(|s| s.as_ref().trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect();
        self
    }

    /// Mengaktifkan atau menonaktifkan pemindaian sub-folder.
    pub fn with_include_subfolders(mut self, include: bool) -> Self {
        self.include_subfolders = include;
        self
    }

    /// Mengaktifkan atau menonaktifkan pengikutan symlink.
    pub fn with_follow_symlinks(mut self, follow: bool) -> Self {
        self.follow_symlinks = follow;
        self
    }

    /// Membangun set ekstensi yang sudah dinormalisasi untuk pencarian O(1).
    pub(crate) fn normalized_extension_set(&self) -> HashSet<String> {
        self.extensions
            .iter()
            .map(|ext| ext.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|ext| !ext.is_empty())
            .collect()
    }

    /// Memeriksa apakah ukuran berkas lolos filter ukuran minimum.
    pub fn matches_size(&self, size: u64) -> bool {
        size >= self.min_size
    }

    /// Memeriksa apakah path berkas lolos filter ekstensi.
    pub(crate) fn matches_extension(allowed: &HashSet<String>, path: &Path) -> bool {
        if allowed.is_empty() {
            return true;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return false;
        };
        allowed.contains(&ext.to_ascii_lowercase())
    }

    /// Membangun `ignore::overrides::Override` dari `exclude_patterns` untuk sebuah root.
    pub(crate) fn build_overrides(&self, root: &Path) -> Result<Option<Override>> {
        if self.exclude_patterns.is_empty() {
            return Ok(None);
        }

        let mut builder = OverrideBuilder::new(root);
        for raw_pattern in &self.exclude_patterns {
            let trimmed = raw_pattern.trim();
            if trimmed.is_empty() {
                continue;
            }
            // Pada `ignore::OverrideBuilder`, pola dengan awalan `!` berarti mengecualikan.
            let exclude_glob = if trimmed.starts_with('!') {
                trimmed.to_owned()
            } else {
                format!("!{trimmed}")
            };
            builder.add(&exclude_glob).map_err(|err| {
                SfoError::InvalidConfig(format!("pola exclude tidak valid '{trimmed}': {err}"))
            })?;
        }

        let overrides = builder.build().map_err(|err| {
            SfoError::InvalidConfig(format!("gagal membangun filter exclude: {err}"))
        })?;
        Ok(Some(overrides))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_filter_values_match_prd() {
        let filter = ScanFilter::default();
        assert_eq!(filter.min_size, 1_048_576);
        assert!(!filter.follow_symlinks);
        assert!(filter.include_subfolders);
        assert!(filter.extensions.is_empty());
        assert!(filter.exclude_patterns.is_empty());
    }

    #[test]
    fn extension_filter_normalizes_dots_and_case() {
        let filter = ScanFilter::default().with_extensions([".JPG", "png", "  .Pdf  "]);
        let set = filter.normalized_extension_set();
        assert!(ScanFilter::matches_extension(&set, Path::new("photo.jpg")));
        assert!(ScanFilter::matches_extension(&set, Path::new("doc.PDF")));
        assert!(!ScanFilter::matches_extension(&set, Path::new("notes.txt")));
        assert!(!ScanFilter::matches_extension(&set, Path::new("no_ext")));
    }

    #[test]
    fn size_filter_respects_threshold() {
        let filter = ScanFilter::default().with_min_size(MIN_SIZE_1_KB);
        assert!(!filter.matches_size(1_023));
        assert!(filter.matches_size(1_024));
        assert!(filter.matches_size(2_048));
    }
}
