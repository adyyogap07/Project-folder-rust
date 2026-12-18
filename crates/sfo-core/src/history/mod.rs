//! Modul riwayat operasi (`history`) berbasis SQLite dan dukungan Undo (Epik 4C).

pub mod schema;
pub mod undo;

pub use schema::{
    BatchKind, BatchRecord, HistoryStore, OpKind, OpStatus, OperationLog, CURRENT_SCHEMA_VERSION,
};
pub use undo::{undo_batch, UndoFailure, UndoSummary};
