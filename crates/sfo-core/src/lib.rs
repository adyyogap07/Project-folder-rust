//! Core library for Smart File Organizer & Duplicate Finder (`sfo-core`).
//!
//! Seluruh logika inti berada di crate ini tanpa dependensi GUI agar dapat
//! dipakai bersama oleh `sfo-app`, `sfo-cli`, dan suite pengujian.

pub mod automation;
pub mod dedup;
pub mod error;
pub mod executor;
pub mod history;
pub mod logging;
pub mod model;
pub mod organizer;
pub mod platform;
pub mod profile;
pub mod report;
pub mod safety;
pub mod scanner;

pub use automation::{
    install_scheduled_scan, render_cron_line, uninstall_scheduled_scan, DebounceTracker,
    FolderWatcher, ScheduleCadence, ScheduledScanTask, WatchConfig, Weekday,
};
pub use dedup::{
    find_duplicates, find_similar_images, DedupConfig, DedupError, DedupResult, DuplicateGroup,
    HashCache, MasterPolicy, MatchMode, SimilarImageGroup, DEFAULT_PHASH_MAX_DISTANCE,
};
pub use error::{Result, SfoError};
pub use executor::{
    execute_dedup_hardlink, execute_dedup_trash, execute_organize_plan, move_file, move_to_trash,
    replace_duplicate_with_hardlink, ExecutionConfig, ExecutionRecord, ExecutionSummary,
    HardlinkReplacement, ItemOutcome, MoveOutcome, RetryPolicy,
};
pub use history::{
    undo_batch, BatchKind, BatchRecord, HistoryStore, OpKind, OpStatus, OperationLog, UndoFailure,
    UndoSummary, CURRENT_SCHEMA_VERSION,
};
pub use logging::{init_logging, LogConfig, RedactedPath};
pub use model::{FileEntry, FileKind};
pub use organizer::{
    build_plan, extract_exif_date, render_template, CalendarDate, CategoryMap, DateFormat,
    DateSource, DryRunSummary, MovePlan, OrganizePlan, OrganizerRules, RegexRule, SkipReason,
    TemplateContext, MAX_COMPONENT_BYTES,
};
pub use platform::{bytes_to_path, path_to_bytes, FileId, StorageKind};
pub use profile::{
    export_profile_json, export_profile_to_file, import_profile_from_file, import_profile_json,
    OrganizerProfile, ProfileSummary,
};
pub use report::{
    export_dedup_report, export_organize_report, export_scan_report, write_report_file,
    DedupReport, DedupReportRow, OrganizeReport, OrganizeReportRow, ReportFormat, ScanReport,
    ScanReportRow,
};
pub use safety::{
    available_disk_space, check_disk_space, check_path_traversal, check_storage_warning,
    check_write_permission, normalize_path, validate_move_operation, validate_trash_operation,
    verify_file_unchanged, SafetyPolicy, StorageWarning, SystemBlacklist,
};
pub use scanner::{
    scan, ControlState, ScanConfig, ScanControl, ScanEvent, ScanFilter, ScanProgress, ScanResult,
    ScanSkipError, ScanSummary, DEFAULT_MIN_SIZE_BYTES, MIN_SIZE_1_KB, MIN_SIZE_ZERO,
};
