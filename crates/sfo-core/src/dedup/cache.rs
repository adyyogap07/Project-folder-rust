//! Cache hash di SQLite (`hash_cache`) dengan validasi `size`, `mtime`, dan `file_id` (T2.7).

use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::Result;
use crate::model::FileEntry;
use crate::platform::path_to_bytes;

/// Jenis hash yang disimpan di `hash_cache`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HashKind {
    Partial,
    Full,
}

/// Cache hash persisten berbasis SQLite (mode WAL).
pub struct HashCache {
    conn: Mutex<Connection>,
}

impl HashCache {
    /// Membuka atau membuat database SQLite pada `path` dengan mode WAL dan tabel `hash_cache`.
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        Self::init_connection(conn)
    }

    /// Membuat `HashCache` di memori (berguna untuk pengujian).
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init_connection(conn)
    }

    fn init_connection(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS hash_cache (
                path BLOB PRIMARY KEY,
                size INTEGER NOT NULL,
                mtime INTEGER NOT NULL,
                file_id BLOB NOT NULL,
                partial_hash BLOB,
                full_hash BLOB
            );",
        )?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Mengambil hash parsial dari cache jika `size`, `mtime`, dan `file_id` masih cocok.
    pub fn get_partial(&self, entry: &FileEntry) -> Result<Option<[u8; 32]>> {
        self.get_hash(entry, HashKind::Partial)
    }

    /// Mengambil hash penuh dari cache jika `size`, `mtime`, dan `file_id` masih cocok.
    pub fn get_full(&self, entry: &FileEntry) -> Result<Option<[u8; 32]>> {
        self.get_hash(entry, HashKind::Full)
    }

    fn get_hash(&self, entry: &FileEntry, kind: HashKind) -> Result<Option<[u8; 32]>> {
        let path_blob = path_to_bytes(&entry.path);
        let size = i64::try_from(entry.size).unwrap_or(i64::MAX);
        let mtime = system_time_to_nanos(entry.modified);
        let file_id_blob = entry.file_id.to_bytes();

        let column = match kind {
            HashKind::Partial => "partial_hash",
            HashKind::Full => "full_hash",
        };
        let sql = format!(
            "SELECT {column} FROM hash_cache
             WHERE path = ?1 AND size = ?2 AND mtime = ?3 AND file_id = ?4"
        );

        let conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let hash_opt: Option<Option<Vec<u8>>> = conn
            .query_row(
                &sql,
                params![path_blob, size, mtime, file_id_blob.as_slice()],
                |row| row.get(0),
            )
            .optional()?;

        match hash_opt.flatten() {
            Some(bytes) if bytes.len() == 32 => {
                let mut arr = [0u8; 32];
                arr.copy_from_slice(&bytes);
                Ok(Some(arr))
            }
            _ => Ok(None),
        }
    }

    /// Menyimpan atau memperbarui hash parsial untuk satu atau beberapa berkas dalam satu transaksi.
    pub fn put_partial_batch(&self, items: &[(&FileEntry, [u8; 32])]) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }

        let mut conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let tx = conn.transaction()?;

        {
            let mut stmt = tx.prepare(
                "INSERT INTO hash_cache (path, size, mtime, file_id, partial_hash, full_hash)
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL)
                 ON CONFLICT(path) DO UPDATE SET
                    full_hash = CASE
                        WHEN hash_cache.size = excluded.size
                         AND hash_cache.mtime = excluded.mtime
                         AND hash_cache.file_id = excluded.file_id
                        THEN hash_cache.full_hash
                        ELSE NULL
                    END,
                    size = excluded.size,
                    mtime = excluded.mtime,
                    file_id = excluded.file_id,
                    partial_hash = excluded.partial_hash",
            )?;

            for (entry, hash) in items {
                let path_blob = path_to_bytes(&entry.path);
                let size = i64::try_from(entry.size).unwrap_or(i64::MAX);
                let mtime = system_time_to_nanos(entry.modified);
                let file_id_blob = entry.file_id.to_bytes();
                stmt.execute(params![
                    path_blob,
                    size,
                    mtime,
                    file_id_blob.as_slice(),
                    hash.as_slice()
                ])?;
            }
        }

        tx.commit()?;
        Ok(())
    }

    /// Menyimpan atau memperbarui hash penuh untuk satu atau beberapa berkas dalam satu transaksi.
    pub fn put_full_batch(&self, items: &[(&FileEntry, [u8; 32])]) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }

        let mut conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let tx = conn.transaction()?;

        {
            let mut stmt = tx.prepare(
                "INSERT INTO hash_cache (path, size, mtime, file_id, partial_hash, full_hash)
                 VALUES (?1, ?2, ?3, ?4, NULL, ?5)
                 ON CONFLICT(path) DO UPDATE SET
                    partial_hash = CASE
                        WHEN hash_cache.size = excluded.size
                         AND hash_cache.mtime = excluded.mtime
                         AND hash_cache.file_id = excluded.file_id
                        THEN hash_cache.partial_hash
                        ELSE NULL
                    END,
                    size = excluded.size,
                    mtime = excluded.mtime,
                    file_id = excluded.file_id,
                    full_hash = excluded.full_hash",
            )?;

            for (entry, hash) in items {
                let path_blob = path_to_bytes(&entry.path);
                let size = i64::try_from(entry.size).unwrap_or(i64::MAX);
                let mtime = system_time_to_nanos(entry.modified);
                let file_id_blob = entry.file_id.to_bytes();
                stmt.execute(params![
                    path_blob,
                    size,
                    mtime,
                    file_id_blob.as_slice(),
                    hash.as_slice()
                ])?;
            }
        }

        tx.commit()?;
        Ok(())
    }
}

fn system_time_to_nanos(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(dur) => i64::try_from(dur.as_nanos()).unwrap_or(i64::MAX),
        Err(err) => {
            let neg = i64::try_from(err.duration().as_nanos()).unwrap_or(i64::MAX);
            neg.saturating_neg()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use super::*;
    use crate::model::FileKind;
    use crate::platform::FileId;

    fn sample_entry(size: u64, mtime_secs: u64, ino: u64) -> FileEntry {
        FileEntry {
            path: PathBuf::from("/tmp/sample.bin"),
            size,
            modified: UNIX_EPOCH + Duration::from_secs(mtime_secs),
            created: None,
            kind: FileKind::Lainnya,
            file_id: FileId::new(1, ino),
        }
    }

    #[test]
    fn cache_hits_when_metadata_matches_and_misses_on_change() {
        let cache = HashCache::open_in_memory().unwrap();
        let entry = sample_entry(2048, 1_700_000_000, 42);
        let partial = [0xAAu8; 32];
        let full = [0xBBu8; 32];

        cache.put_partial_batch(&[(&entry, partial)]).unwrap();
        cache.put_full_batch(&[(&entry, full)]).unwrap();

        assert_eq!(cache.get_partial(&entry).unwrap(), Some(partial));
        assert_eq!(cache.get_full(&entry).unwrap(), Some(full));

        // Ubah size -> harus miss.
        let changed_size = sample_entry(4096, 1_700_000_000, 42);
        assert_eq!(cache.get_full(&changed_size).unwrap(), None);

        // Ubah mtime -> harus miss.
        let changed_mtime = sample_entry(2048, 1_700_000_001, 42);
        assert_eq!(cache.get_full(&changed_mtime).unwrap(), None);

        // Ubah file_id -> harus miss.
        let changed_id = sample_entry(2048, 1_700_000_000, 99);
        assert_eq!(cache.get_full(&changed_id).unwrap(), None);
    }
}
