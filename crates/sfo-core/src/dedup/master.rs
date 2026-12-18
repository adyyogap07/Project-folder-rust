//! Pemilihan berkas master dalam satu grup duplikat (T2.5).
//!
//! Urutan prioritas sesuai PRD 5.3:
//! 1. Berada di folder prioritas yang ditentukan pengguna.
//! 2. Berkas tertua (berdasarkan waktu pembuatan atau modifikasi).
//! 3. Nama paling bersih (tanpa pola salinan seperti `(1)`, `- copy`, `_copy`).

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::model::FileEntry;

/// Kebijakan pemilihan berkas master (T2.5, T6.4).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MasterPolicy {
    /// Daftar folder prioritas (indeks lebih kecil = prioritas lebih tinggi).
    pub priority_folders: Vec<PathBuf>,
    /// Daftar folder dengan prioritas rendah (mis. Downloads/Temp), dipilih paling akhir.
    #[serde(default)]
    pub deprioritized_folders: Vec<PathBuf>,
    /// Jika `true`, gunakan `created` bila tersedia sebelum jatuh ke `modified`.
    pub use_created_time: bool,
    /// Pola nama yang diprioritaskan (mis. `"final"`, `"original"`).
    #[serde(default)]
    pub preferred_name_patterns: Vec<String>,
    /// Pola nama tambahan yang dihindari (mis. `"draft"`, `"backup"`, `"old"`).
    #[serde(default)]
    pub avoid_name_patterns: Vec<String>,
    /// Jika `true`, lebih memilih path keseluruhan yang lebih pendek sebagai tie-breaker awal.
    #[serde(default)]
    pub prefer_shorter_path: bool,
}

impl MasterPolicy {
    /// Menetapkan daftar folder prioritas.
    pub fn with_priority_folders(mut self, folders: Vec<PathBuf>) -> Self {
        self.priority_folders = folders;
        self
    }

    /// Menetapkan daftar folder yang dihindari sebagai master (prioritas paling rendah).
    pub fn with_deprioritized_folders(mut self, folders: Vec<PathBuf>) -> Self {
        self.deprioritized_folders = folders;
        self
    }

    /// Mengatur apakah waktu pembuatan (`created`) diprioritaskan daripada `modified`.
    pub fn with_use_created_time(mut self, use_created: bool) -> Self {
        self.use_created_time = use_created;
        self
    }

    /// Menambahkan pola nama yang diprioritaskan sebagai master (tidak peka huruf besar/kecil).
    pub fn with_preferred_name_patterns<I, S>(mut self, patterns: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        self.preferred_name_patterns = patterns
            .into_iter()
            .map(|s| s.as_ref().trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        self
    }

    /// Menambahkan pola nama tambahan yang dihindari sebagai master (tidak peka huruf besar/kecil).
    pub fn with_avoid_name_patterns<I, S>(mut self, patterns: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        self.avoid_name_patterns = patterns
            .into_iter()
            .map(|s| s.as_ref().trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        self
    }

    /// Mengaktifkan tie-breaker path lebih pendek.
    pub fn with_prefer_shorter_path(mut self, prefer: bool) -> Self {
        self.prefer_shorter_path = prefer;
        self
    }
}

/// Memilih indeks berkas master terbaik dari `files`, mengabaikan indeks di `hardlinks`.
///
/// Mengembalikan `0` bila `files` kosong.
pub fn select_master(files: &[FileEntry], hardlinks: &[usize], policy: &MasterPolicy) -> usize {
    let mut best_idx: Option<usize> = None;

    for (idx, entry) in files.iter().enumerate() {
        if hardlinks.contains(&idx) {
            continue;
        }
        match best_idx {
            None => best_idx = Some(idx),
            Some(current_best) => {
                if compare_master_candidate(entry, &files[current_best], policy) == Ordering::Less {
                    best_idx = Some(idx);
                }
            }
        }
    }

    best_idx.unwrap_or(0)
}

fn compare_master_candidate(a: &FileEntry, b: &FileEntry, policy: &MasterPolicy) -> Ordering {
    // 1. Folder prioritas & folder deprioritas (skor lebih kecil = lebih baik).
    let prio_a = folder_rank(&a.path, policy);
    let prio_b = folder_rank(&b.path, policy);
    let ord = prio_a.cmp(&prio_b);
    if ord != Ordering::Equal {
        return ord;
    }

    // 2. Pola nama prioritas / dihindari lanjutan bila dikonfigurasi (T6.4).
    let name_rank_a = advanced_name_rank(&a.path, policy);
    let name_rank_b = advanced_name_rank(&b.path, policy);
    let ord = name_rank_a.cmp(&name_rank_b);
    if ord != Ordering::Equal {
        return ord;
    }

    // 3. Tertua (timestamp lebih kecil = lebih baik).
    let time_a = effective_timestamp(a, policy.use_created_time);
    let time_b = effective_timestamp(b, policy.use_created_time);
    let ord = time_a.cmp(&time_b);
    if ord != Ordering::Equal {
        return ord;
    }

    // 4. Nama paling bersih (skor penalti lebih kecil = lebih baik, lalu nama lebih pendek).
    let score_a = copy_name_penalty(&a.path);
    let score_b = copy_name_penalty(&b.path);
    let ord = score_a.cmp(&score_b);
    if ord != Ordering::Equal {
        return ord;
    }

    if policy.prefer_shorter_path {
        let plen_a = a.path.as_os_str().len();
        let plen_b = b.path.as_os_str().len();
        let ord = plen_a.cmp(&plen_b);
        if ord != Ordering::Equal {
            return ord;
        }
    }

    let len_a = a.path.file_name().map_or(usize::MAX, |n| n.len());
    let len_b = b.path.file_name().map_or(usize::MAX, |n| n.len());
    let ord = len_a.cmp(&len_b);
    if ord != Ordering::Equal {
        return ord;
    }

    // Tie-breaker deterministik berdasarkan path.
    a.path.cmp(&b.path)
}

fn folder_rank(path: &Path, policy: &MasterPolicy) -> (u8, usize) {
    for (idx, folder) in policy.priority_folders.iter().enumerate() {
        if path.starts_with(folder) {
            return (0, idx);
        }
    }
    for (idx, folder) in policy.deprioritized_folders.iter().enumerate() {
        if path.starts_with(folder) {
            return (2, idx);
        }
    }
    (1, 0)
}

fn advanced_name_rank(path: &Path, policy: &MasterPolicy) -> i32 {
    if policy.preferred_name_patterns.is_empty() && policy.avoid_name_patterns.is_empty() {
        return 0;
    }
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    let mut score: i32 = 0;
    for pat in &policy.preferred_name_patterns {
        let needle = pat.trim().to_ascii_lowercase();
        if !needle.is_empty() && name.contains(&needle) {
            score -= 10;
        }
    }
    for pat in &policy.avoid_name_patterns {
        let needle = pat.trim().to_ascii_lowercase();
        if !needle.is_empty() && name.contains(&needle) {
            score += 10;
        }
    }
    score
}

fn effective_timestamp(entry: &FileEntry, use_created: bool) -> SystemTime {
    if use_created {
        entry.created.unwrap_or(entry.modified)
    } else {
        entry.modified
    }
}

/// Menghitung penalti kebersihan nama berkas.
///
/// Mengembalikan `0` untuk nama bersih, dan nilai > 0 bila mengandung pola salinan
/// seperti `(1)`, `- copy`, `_copy`, `copy of`, atau `salinan`.
pub fn copy_name_penalty(path: &Path) -> u8 {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    let mut penalty: u8 = 0;

    if stem.contains(" - copy")
        || stem.contains("-copy")
        || stem.contains("_copy")
        || stem.ends_with(" copy")
        || stem.starts_with("copy of ")
        || stem.contains("salinan")
    {
        penalty = penalty.saturating_add(2);
    }

    if has_parenthesized_number_suffix(&stem) {
        penalty = penalty.saturating_add(1);
    }

    penalty
}

fn has_parenthesized_number_suffix(stem: &str) -> bool {
    let trimmed = stem.trim_end();
    let Some(without_close) = trimmed.strip_suffix(')') else {
        return false;
    };
    let Some(open_pos) = without_close.rfind('(') else {
        return false;
    };
    let inside = &without_close[open_pos + 1..];
    !inside.is_empty() && inside.chars().all(|c| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::model::FileKind;
    use crate::platform::FileId;

    fn make_entry(path: &str, secs: u64, ino: u64) -> FileEntry {
        FileEntry {
            path: PathBuf::from(path),
            size: 4096,
            modified: SystemTime::UNIX_EPOCH + Duration::from_secs(secs),
            created: None,
            kind: FileKind::Gambar,
            file_id: FileId::new(1, ino),
        }
    }

    #[test]
    fn prefers_priority_folder_first() {
        let files = vec![
            make_entry("/downloads/foto.jpg", 100, 1),
            make_entry("/documents/foto (1).jpg", 500, 2),
        ];
        let policy =
            MasterPolicy::default().with_priority_folders(vec![PathBuf::from("/documents")]);
        assert_eq!(select_master(&files, &[], &policy), 1);
    }

    #[test]
    fn prefers_oldest_when_priority_is_equal() {
        let files = vec![
            make_entry("/downloads/foto.jpg", 500, 1),
            make_entry("/desktop/foto (1).jpg", 100, 2),
        ];
        assert_eq!(select_master(&files, &[], &MasterPolicy::default()), 1);
    }

    #[test]
    fn prefers_cleanest_name_when_priority_and_time_are_equal() {
        let files = vec![
            make_entry("/downloads/foto (1).jpg", 200, 1),
            make_entry("/downloads/foto - copy.jpg", 200, 2),
            make_entry("/downloads/foto.jpg", 200, 3),
        ];
        assert_eq!(select_master(&files, &[], &MasterPolicy::default()), 2);
    }
}
