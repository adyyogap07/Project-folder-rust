//! Skema SQLite, migrasi berbasis `schema_version`, dan penyimpanan riwayat operasi (T4.18–T4.23, T4.26).

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{Result, SfoError};
use crate::organizer::OrganizerRules;
use crate::platform::{bytes_to_path, path_to_bytes};
use crate::profile::{validate_profile_name, OrganizerProfile, ProfileSummary};

/// Versi skema SQLite saat ini.
pub const CURRENT_SCHEMA_VERSION: i64 = 1;

/// Jenis batch eksekusi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BatchKind {
    Organize,
    Dedupe,
}

impl BatchKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Organize => "organize",
            Self::Dedupe => "dedupe",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "organize" => Some(Self::Organize),
            "dedupe" => Some(Self::Dedupe),
            _ => None,
        }
    }
}

/// Jenis operasi per berkas (sesuai DESAIN.md bagian 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpKind {
    Move,
    Copy,
    Trash,
    Link,
    Attr,
}

impl OpKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Move => "Move",
            Self::Copy => "Copy",
            Self::Trash => "Trash",
            Self::Link => "Link",
            Self::Attr => "Attr",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "Move" => Some(Self::Move),
            "Copy" => Some(Self::Copy),
            "Trash" => Some(Self::Trash),
            "Link" => Some(Self::Link),
            "Attr" => Some(Self::Attr),
            _ => None,
        }
    }
}

/// Status operasi dalam alur integritas data (T4.22).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpStatus {
    Pending,
    Done,
    Failed,
    Undone,
}

impl OpStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "Pending",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Undone => "Undone",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "Pending" => Some(Self::Pending),
            "Done" => Some(Self::Done),
            "Failed" => Some(Self::Failed),
            "Undone" => Some(Self::Undone),
            _ => None,
        }
    }
}

/// Catatan satu batch eksekusi di tabel `batches`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchRecord {
    pub id: i64,
    pub created_at: i64,
    pub kind: BatchKind,
    pub summary: Option<String>,
}

/// Catatan satu operasi berkas di tabel `operations` (DESAIN.md bagian 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationLog {
    pub id: i64,
    pub batch_id: i64,
    pub timestamp: i64,
    pub op: OpKind,
    pub from: PathBuf,
    pub to: Option<PathBuf>,
    pub status: OpStatus,
    pub error: Option<String>,
}

/// Penyimpanan riwayat persisten berbasis SQLite dalam mode WAL.
pub struct HistoryStore {
    conn: Mutex<Connection>,
}

impl HistoryStore {
    /// Membuka atau membuat database SQLite pada `path` serta menjalankan migrasi skema.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    /// Membuka database riwayat di memori (untuk unit/integration test).
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;

        migrate(&mut conn)?;

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Mengembalikan versi skema database saat ini.
    pub fn schema_version(&self) -> Result<i64> {
        let conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let version: i64 =
            conn.query_row("SELECT version FROM schema_version LIMIT 1", [], |row| {
                row.get(0)
            })?;
        Ok(version)
    }

    /// Memulai batch baru di dalam transaksi dan mengembalikan `batch_id`.
    pub fn begin_batch(&self, kind: BatchKind) -> Result<i64> {
        let mut conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let tx = conn.transaction()?;
        let now = unix_timestamp_secs();
        tx.execute(
            "INSERT INTO batches (created_at, kind, summary) VALUES (?1, ?2, NULL)",
            params![now, kind.as_str()],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(id)
    }

    /// Memperbarui ringkasan batch setelah seluruh operasi selesai.
    pub fn finish_batch(&self, batch_id: i64, summary: &str) -> Result<()> {
        let mut conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE batches SET summary = ?1 WHERE id = ?2",
            params![summary, batch_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Mencatat operasi baru dengan status `Pending` dalam transaksi tersendiri (T4.20, T4.22).
    pub fn record_pending_op(
        &self,
        batch_id: i64,
        op: OpKind,
        from: &Path,
        to: Option<&Path>,
    ) -> Result<i64> {
        let mut conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let tx = conn.transaction()?;
        let now = unix_timestamp_secs();
        let src_blob = path_to_bytes(from);
        let dst_blob = to.map(path_to_bytes);

        tx.execute(
            "INSERT INTO operations (batch_id, timestamp, op_kind, src, dst, status, error)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
            params![
                batch_id,
                now,
                op.as_str(),
                src_blob,
                dst_blob,
                OpStatus::Pending.as_str()
            ],
        )?;
        let op_id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(op_id)
    }

    /// Mengubah status operasi menjadi `Done`.
    pub fn mark_op_done(&self, op_id: i64) -> Result<()> {
        self.update_op_status(op_id, OpStatus::Done, None)
    }

    /// Mengubah status operasi menjadi `Failed` beserta pesan error.
    pub fn mark_op_failed(&self, op_id: i64, error: &str) -> Result<()> {
        self.update_op_status(op_id, OpStatus::Failed, Some(error))
    }

    /// Mengubah status operasi menjadi `Undone` setelah undo berhasil.
    pub fn mark_op_undone(&self, op_id: i64) -> Result<()> {
        self.update_op_status(op_id, OpStatus::Undone, None)
    }

    fn update_op_status(&self, op_id: i64, status: OpStatus, error: Option<&str>) -> Result<()> {
        let mut conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE operations SET status = ?1, error = ?2 WHERE id = ?3",
            params![status.as_str(), error, op_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Mengambil semua operasi yang masih berstatus `Pending` saat startup untuk crash recovery (T4.23).
    pub fn find_pending_operations(&self) -> Result<Vec<OperationLog>> {
        let conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut stmt = conn.prepare(
            "SELECT id, batch_id, timestamp, op_kind, src, dst, status, error
             FROM operations
             WHERE status = 'Pending'
             ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([], row_to_operation_log)?;
        collect_rows(rows)
    }

    /// Mengambil daftar batch terbaru ke terlama.
    pub fn list_batches(&self) -> Result<Vec<BatchRecord>> {
        let conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut stmt = conn.prepare(
            "SELECT id, created_at, kind, summary
             FROM batches
             ORDER BY id DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            let kind_str: String = row.get(2)?;
            let kind = BatchKind::parse(&kind_str).unwrap_or(BatchKind::Organize);
            Ok(BatchRecord {
                id: row.get(0)?,
                created_at: row.get(1)?,
                kind,
                summary: row.get(3)?,
            })
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(SfoError::Database)
    }

    /// Mengambil seluruh operasi dalam suatu batch (urut menaik berdasarkan `id`).
    pub fn get_batch_operations(&self, batch_id: i64) -> Result<Vec<OperationLog>> {
        let conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut stmt = conn.prepare(
            "SELECT id, batch_id, timestamp, op_kind, src, dst, status, error
             FROM operations
             WHERE batch_id = ?1
             ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([batch_id], row_to_operation_log)?;
        collect_rows(rows)
    }

    /// Menghapus seluruh riwayat operasi dan batch dari database (T4.26).
    ///
    /// Profil pengguna dan cache hash tidak ikut dihapus oleh fungsi ini.
    pub fn clear_history(&self) -> Result<()> {
        let mut conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM operations", [])?;
        tx.execute("DELETE FROM batches", [])?;
        tx.commit()?;
        tracing::info!("seluruh riwayat operasi dan batch telah dihapus");
        Ok(())
    }

    /// Menyimpan atau memperbarui profile aturan organizer di tabel `profiles` (T3.11, T6.2).
    pub fn save_profile(&self, name: &str, rules: &OrganizerRules) -> Result<i64> {
        let trimmed = name.trim();
        validate_profile_name(trimmed)?;
        let rules_json = serde_json::to_string(rules)?;
        let now = unix_timestamp_secs();

        let mut conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO profiles (name, rules_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(name) DO UPDATE SET
                rules_json = excluded.rules_json,
                updated_at = excluded.updated_at",
            params![trimmed, rules_json, now],
        )?;
        let id: i64 = tx.query_row(
            "SELECT id FROM profiles WHERE name = ?1",
            [trimmed],
            |row| row.get(0),
        )?;
        tx.commit()?;
        Ok(id)
    }

    /// Memuat satu profile berdasarkan nama (T6.2).
    pub fn load_profile(&self, name: &str) -> Result<OrganizerProfile> {
        let trimmed = name.trim();
        validate_profile_name(trimmed)?;

        let conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let row_opt: Option<(String, String, i64)> = conn
            .query_row(
                "SELECT name, rules_json, updated_at FROM profiles WHERE name = ?1",
                [trimmed],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;

        let Some((db_name, rules_json, updated_at)) = row_opt else {
            return Err(SfoError::InvalidConfig(format!(
                "profile '{trimmed}' tidak ditemukan"
            )));
        };
        let rules: OrganizerRules = serde_json::from_str(&rules_json)?;
        Ok(OrganizerProfile {
            name: db_name,
            rules,
            updated_at,
        })
    }

    /// Mengambil daftar seluruh profile yang tersimpan, urut terbaru ke terlama (T6.2).
    pub fn list_profiles(&self) -> Result<Vec<ProfileSummary>> {
        let conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut stmt = conn.prepare(
            "SELECT id, name, updated_at FROM profiles ORDER BY updated_at DESC, name ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(ProfileSummary {
                id: row.get(0)?,
                name: row.get(1)?,
                updated_at: row.get(2)?,
            })
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(SfoError::Database)
    }

    /// Mengganti nama profile yang sudah ada (T6.2).
    pub fn rename_profile(&self, old_name: &str, new_name: &str) -> Result<()> {
        let old_trimmed = old_name.trim();
        let new_trimmed = new_name.trim();
        validate_profile_name(old_trimmed)?;
        validate_profile_name(new_trimmed)?;

        if old_trimmed == new_trimmed {
            return Ok(());
        }

        let now = unix_timestamp_secs();
        let mut conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let tx = conn.transaction()?;

        let conflict: Option<i64> = tx
            .query_row(
                "SELECT id FROM profiles WHERE name = ?1",
                [new_trimmed],
                |row| row.get(0),
            )
            .optional()?;
        if conflict.is_some() {
            return Err(SfoError::InvalidConfig(format!(
                "profile dengan nama '{new_trimmed}' sudah ada"
            )));
        }

        let affected = tx.execute(
            "UPDATE profiles SET name = ?1, updated_at = ?2 WHERE name = ?3",
            params![new_trimmed, now, old_trimmed],
        )?;
        if affected == 0 {
            return Err(SfoError::InvalidConfig(format!(
                "profile '{old_trimmed}' tidak ditemukan"
            )));
        }
        tx.commit()?;
        Ok(())
    }

    /// Menghapus profile berdasarkan nama. Mengembalikan `true` jika ada baris yang terhapus (T6.2).
    pub fn delete_profile(&self, name: &str) -> Result<bool> {
        let trimmed = name.trim();
        validate_profile_name(trimmed)?;

        let mut conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let tx = conn.transaction()?;
        let affected = tx.execute("DELETE FROM profiles WHERE name = ?1", [trimmed])?;
        tx.commit()?;
        Ok(affected > 0)
    }
}

fn migrate(conn: &mut Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_version (
            version INTEGER NOT NULL
        );",
    )?;

    let current_version: Option<i64> = conn
        .query_row("SELECT version FROM schema_version LIMIT 1", [], |row| {
            row.get(0)
        })
        .optional()?;

    let version = match current_version {
        Some(v) => v,
        None => {
            let tx = conn.transaction()?;
            tx.execute("INSERT INTO schema_version (version) VALUES (0)", [])?;
            tx.commit()?;
            0
        }
    };

    if version > CURRENT_SCHEMA_VERSION {
        return Err(SfoError::InvalidConfig(format!(
            "versi database ({version}) lebih baru daripada versi aplikasi ({CURRENT_SCHEMA_VERSION})"
        )));
    }

    if version < 1 {
        let tx = conn.transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS batches (
                id INTEGER PRIMARY KEY,
                created_at INTEGER NOT NULL,
                kind TEXT NOT NULL,
                summary TEXT
            );

            CREATE TABLE IF NOT EXISTS operations (
                id INTEGER PRIMARY KEY,
                batch_id INTEGER NOT NULL REFERENCES batches(id),
                timestamp INTEGER NOT NULL,
                op_kind TEXT NOT NULL,
                src BLOB NOT NULL,
                dst BLOB,
                status TEXT NOT NULL,
                error TEXT
            );

            CREATE INDEX IF NOT EXISTS idx_operations_batch
                ON operations(batch_id);

            CREATE INDEX IF NOT EXISTS idx_operations_status
                ON operations(status);

            CREATE TABLE IF NOT EXISTS profiles (
                id INTEGER PRIMARY KEY,
                name TEXT UNIQUE NOT NULL,
                rules_json TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS hash_cache (
                path BLOB PRIMARY KEY,
                size INTEGER NOT NULL,
                mtime INTEGER NOT NULL,
                file_id BLOB NOT NULL,
                partial_hash BLOB,
                full_hash BLOB
            );

            UPDATE schema_version SET version = 1;",
        )?;
        tx.commit()?;
    }

    Ok(())
}

fn row_to_operation_log(row: &rusqlite::Row<'_>) -> rusqlite::Result<OperationLog> {
    let op_str: String = row.get(3)?;
    let src_blob: Vec<u8> = row.get(4)?;
    let dst_blob: Option<Vec<u8>> = row.get(5)?;
    let status_str: String = row.get(6)?;

    let op = OpKind::parse(&op_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            3,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("op_kind tidak dikenal: {op_str}"),
            )),
        )
    })?;

    let status = OpStatus::parse(&status_str).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            6,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("status tidak dikenal: {status_str}"),
            )),
        )
    })?;

    let from = bytes_to_path(&src_blob).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            4,
            rusqlite::types::Type::Blob,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "gagal mendekode BLOB src path",
            )),
        )
    })?;

    let to = match dst_blob {
        Some(blob) => {
            let p = bytes_to_path(&blob).ok_or_else(|| {
                rusqlite::Error::FromSqlConversionFailure(
                    5,
                    rusqlite::types::Type::Blob,
                    Box::new(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "gagal mendekode BLOB dst path",
                    )),
                )
            })?;
            Some(p)
        }
        None => None,
    };

    Ok(OperationLog {
        id: row.get(0)?,
        batch_id: row.get(1)?,
        timestamp: row.get(2)?,
        op,
        from,
        to,
        status,
        error: row.get(7)?,
    })
}

fn collect_rows<I>(rows: I) -> Result<Vec<OperationLog>>
where
    I: Iterator<Item = rusqlite::Result<OperationLog>>,
{
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(SfoError::Database)
}

fn unix_timestamp_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_initializes_all_tables_and_tracks_version() {
        let store = HistoryStore::open_in_memory().unwrap();
        assert_eq!(store.schema_version().unwrap(), CURRENT_SCHEMA_VERSION);
        assert!(store.list_batches().unwrap().is_empty());
        assert!(store.find_pending_operations().unwrap().is_empty());
    }

    #[test]
    fn pending_operations_are_detected_until_marked_done_or_failed() {
        let store = HistoryStore::open_in_memory().unwrap();
        let batch_id = store.begin_batch(BatchKind::Organize).unwrap();

        let op1 = store
            .record_pending_op(
                batch_id,
                OpKind::Move,
                Path::new("a.txt"),
                Some(Path::new("b.txt")),
            )
            .unwrap();
        let op2 = store
            .record_pending_op(batch_id, OpKind::Trash, Path::new("c.txt"), None)
            .unwrap();

        let pending = store.find_pending_operations().unwrap();
        assert_eq!(pending.len(), 2);

        store.mark_op_done(op1).unwrap();
        let pending_after = store.find_pending_operations().unwrap();
        assert_eq!(pending_after.len(), 1);
        assert_eq!(pending_after[0].id, op2);

        store.mark_op_failed(op2, "terkunci").unwrap();
        assert!(store.find_pending_operations().unwrap().is_empty());
    }
}
