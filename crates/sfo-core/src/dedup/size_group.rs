//! Tahap 1 dedup: pengelompokan berdasarkan ukuran (dan opsional nama berkas) (T2.1, T2.6).

use std::collections::HashMap;
use std::ffi::OsString;

use serde::{Deserialize, Serialize};

use crate::model::FileEntry;

/// Mode pencocokan kandidat duplikat (T2.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MatchMode {
    /// Cocokkan berdasarkan isi berkas saja (default).
    #[default]
    ContentOnly,
    /// Cocokkan berdasarkan nama berkas dan isi berkas.
    NameAndContent,
}

/// Mengelompokkan `FileEntry` berdasarkan ukuran (atau ukuran + nama berkas bila
/// `MatchMode::NameAndContent`) dan membuang semua grup berukuran tunggal (`< 2`).
pub fn group_by_size(entries: Vec<FileEntry>, mode: MatchMode) -> Vec<Vec<FileEntry>> {
    match mode {
        MatchMode::ContentOnly => {
            let mut map: HashMap<u64, Vec<FileEntry>> = HashMap::new();
            for entry in entries {
                map.entry(entry.size).or_default().push(entry);
            }
            map.into_values().filter(|group| group.len() >= 2).collect()
        }
        MatchMode::NameAndContent => {
            let mut map: HashMap<(u64, OsString), Vec<FileEntry>> = HashMap::new();
            for entry in entries {
                let name = entry
                    .path
                    .file_name()
                    .map(|n| n.to_os_string())
                    .unwrap_or_default();
                map.entry((entry.size, name)).or_default().push(entry);
            }
            map.into_values().filter(|group| group.len() >= 2).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::SystemTime;

    use super::*;
    use crate::model::FileKind;
    use crate::platform::FileId;

    fn make_entry(name: &str, size: u64, ino: u64) -> FileEntry {
        FileEntry {
            path: PathBuf::from(name),
            size,
            modified: SystemTime::UNIX_EPOCH,
            created: None,
            kind: FileKind::Lainnya,
            file_id: FileId::new(1, ino),
        }
    }

    #[test]
    fn discards_singletons_in_content_only_mode() {
        let entries = vec![
            make_entry("a.bin", 100, 1),
            make_entry("b.bin", 200, 2),
            make_entry("c.bin", 100, 3),
        ];
        let groups = group_by_size(entries, MatchMode::ContentOnly);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].len(), 2);
    }

    #[test]
    fn name_and_content_mode_separates_different_filenames() {
        let entries = vec![
            make_entry("dir1/foto.jpg", 500, 1),
            make_entry("dir2/foto.jpg", 500, 2),
            make_entry("dir3/lain.jpg", 500, 3),
        ];
        let groups = group_by_size(entries, MatchMode::NameAndContent);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].len(), 2);
    }
}
