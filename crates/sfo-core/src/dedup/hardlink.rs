//! Tahap 2 dedup: deteksi hardlink berdasarkan `FileId` (T2.2).
//!
//! Berkas yang berbagi `FileId` yang sama menunjuk ke data fisik yang sama
//! sehingga tidak menambah penggunaan ruang dan tidak dihitung sebagai duplikat.

use std::collections::{HashMap, HashSet};

use crate::model::FileEntry;
use crate::platform::FileId;

/// Hasil pemisahan antara representatif unik per `FileId` dan hardlink tambahannya.
#[derive(Debug, Clone)]
pub struct HardlinkPartition {
    /// Satu berkas representatif per `FileId` unik (yang akan di-hash).
    pub representatives: Vec<FileEntry>,
    /// Daftar hardlink tambahan untuk setiap `FileId` yang memiliki lebih dari satu path.
    pub extras_by_id: HashMap<FileId, Vec<FileEntry>>,
}

/// Memisahkan entri dalam satu grup ukuran berdasarkan `FileId`.
///
/// Jika sebuah grup hanya berisi satu `FileId` unik (semua berkas adalah hardlink
/// satu sama lain), `representatives.len()` akan menjadi 1 sehingga grup tersebut
/// tidak dihitung sebagai duplikat.
pub fn partition_hardlinks(entries: Vec<FileEntry>) -> HardlinkPartition {
    let mut representatives = Vec::new();
    let mut extras_by_id: HashMap<FileId, Vec<FileEntry>> = HashMap::new();
    let mut seen: HashSet<FileId> = HashSet::new();

    for entry in entries {
        if seen.insert(entry.file_id) {
            representatives.push(entry);
        } else {
            extras_by_id.entry(entry.file_id).or_default().push(entry);
        }
    }

    HardlinkPartition {
        representatives,
        extras_by_id,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::SystemTime;

    use super::*;
    use crate::model::FileKind;

    fn make_entry(path: &str, ino: u64) -> FileEntry {
        FileEntry {
            path: PathBuf::from(path),
            size: 1024,
            modified: SystemTime::UNIX_EPOCH,
            created: None,
            kind: FileKind::Lainnya,
            file_id: FileId::new(1, ino),
        }
    }

    #[test]
    fn groups_hardlinks_under_single_representative() {
        let entries = vec![
            make_entry("a.bin", 10),
            make_entry("a_link.bin", 10),
            make_entry("b.bin", 20),
        ];
        let part = partition_hardlinks(entries);
        assert_eq!(part.representatives.len(), 2);
        assert_eq!(
            part.extras_by_id.get(&FileId::new(1, 10)).map(Vec::len),
            Some(1)
        );
    }

    #[test]
    fn all_hardlinks_yield_only_one_representative() {
        let entries = vec![make_entry("a.bin", 10), make_entry("b.bin", 10)];
        let part = partition_hardlinks(entries);
        assert_eq!(part.representatives.len(), 1);
    }
}
