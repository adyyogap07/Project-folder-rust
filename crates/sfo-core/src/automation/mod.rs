//! Modul automasi penjadwalan scan dan watcher folder real-time (Epik 11).

pub mod schedule;
pub mod watcher;

pub use schedule::{
    build_windows_schtasks_create_args, build_windows_schtasks_delete_args, install_scheduled_scan,
    merge_crontab_entry, remove_crontab_entry, render_cron_line, uninstall_scheduled_scan,
    ScheduleCadence, ScheduledScanTask, Weekday,
};
pub use watcher::{
    is_transient_in_progress_file, DebounceTracker, FolderWatcher, WatchConfig,
    DEFAULT_STABILITY_DELAY, DEFAULT_WATCH_DEBOUNCE,
};
