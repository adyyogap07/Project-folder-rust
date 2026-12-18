//! Pelaksana perintah CLI dengan dukungan dry-run default, format teks/JSON/CSV,
//! serta exit code yang konsisten untuk skrip (T10.2–T10.4).

use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use sfo_core::{
    build_plan, execute_dedup_trash, execute_organize_plan, export_dedup_report,
    export_organize_report, export_scan_report, find_duplicates, install_scheduled_scan,
    render_cron_line, scan, undo_batch, uninstall_scheduled_scan, BatchRecord, DedupConfig,
    DedupResult, ExecutionConfig, ExecutionSummary, FolderWatcher, HashCache, HistoryStore,
    MasterPolicy, OpStatus, OperationLog, OrganizePlan, OrganizerRules, RegexRule, Result,
    RetryPolicy, SafetyPolicy, ScanConfig, ScanControl, ScanFilter, ScanResult, ScheduleCadence,
    ScheduledScanTask, SfoError, UndoSummary, WatchConfig,
};

use crate::cli::{parse_hh_mm, Cli, CliCadence, Commands, OutputFormat, ScanArgs, ScheduleAction};

/// Batas konfirmasi batch besar di CLI (selaras dengan GUI T5.21).
const LARGE_BATCH_THRESHOLD: usize = 500;

/// Kode keluar konsisten untuk skrip otomasi (T10.4).
pub const EXIT_OK: u8 = 0;
pub const EXIT_ERROR: u8 = 1;
pub const EXIT_PARTIAL_FAILURE: u8 = 2;
pub const EXIT_SAFETY_OR_CONFIRMATION: u8 = 3;
pub const EXIT_INVALID_INPUT: u8 = 4;

/// Menjalankan perintah CLI dan mengembalikan `ExitCode`.
pub fn run_cli(cli: Cli) -> ExitCode {
    match execute(cli) {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::from(map_error_exit_code(&err))
        }
    }
}

/// Memetakan `SfoError` ke kode keluar deterministik.
pub fn map_error_exit_code(err: &SfoError) -> u8 {
    match err {
        SfoError::SafetyViolation(_) | SfoError::InsufficientDiskSpace { .. } => {
            EXIT_SAFETY_OR_CONFIRMATION
        }
        SfoError::InvalidConfig(_) | SfoError::Json(_) => EXIT_INVALID_INPUT,
        SfoError::NeedsRescan => EXIT_PARTIAL_FAILURE,
        SfoError::Io(_)
        | SfoError::LoggingInit(_)
        | SfoError::Database(_)
        | SfoError::ThreadPool(_)
        | SfoError::Trash(_) => EXIT_ERROR,
    }
}

fn execute(cli: Cli) -> Result<u8> {
    let db_dir = cli.db_dir.unwrap_or_else(default_data_dir);
    std::fs::create_dir_all(&db_dir)?;
    let history = HistoryStore::open(&db_dir.join("sfo_history.db"))?;
    let hash_cache = HashCache::open(&db_dir.join("sfo_hash_cache.db"))?;
    let format = cli.format;

    match cli.command {
        Commands::Scan {
            scan: scan_args,
            dedupe,
            match_mode,
            priority_folders,
        } => {
            let scanned = run_scan(&scan_args)?;
            if dedupe {
                let policy = MasterPolicy::default().with_priority_folders(priority_folders);
                let dedup_cfg = DedupConfig::default()
                    .with_match_mode(match_mode.into())
                    .with_master_policy(policy);
                let dedup = find_duplicates(
                    scanned.entries,
                    &dedup_cfg,
                    Some(&hash_cache),
                    &ScanControl::new(),
                )?;
                print_dedup(&dedup, format)?;
            } else {
                print_scan(&scanned, format)?;
            }
            Ok(if scanned.summary.skipped_errors > 0 {
                EXIT_PARTIAL_FAILURE
            } else {
                EXIT_OK
            })
        }

        Commands::Organize {
            scan: scan_args,
            target,
            no_category,
            no_date,
            date_source,
            date_format,
            template,
            regex_pattern,
            regex_target,
            profile,
            execute,
            ack_large,
        } => {
            let scanned = run_scan(&scan_args)?;
            let rules = if let Some(profile_name) = profile {
                history.load_profile(&profile_name)?.rules
            } else {
                let mut r = OrganizerRules::default()
                    .with_by_category(!no_category)
                    .with_by_date(!no_date)
                    .with_date_source(date_source.into())
                    .with_date_format(date_format.into());
                if let Some(t) = template {
                    r = r.with_custom_template(t);
                }
                if let (Some(pat), Some(tgt)) = (regex_pattern, regex_target) {
                    r = r.with_regex_rules(vec![RegexRule::new("cli_regex", pat, tgt)?]);
                }
                r
            };

            let plan = build_plan(&scanned.entries, &target, &rules)?;

            let active_count = plan.plans.iter().filter(|p| p.is_active()).count();
            if execute && active_count > LARGE_BATCH_THRESHOLD && !ack_large {
                return Err(SfoError::SafetyViolation(format!(
                    "batch berisi {active_count} berkas (> {LARGE_BATCH_THRESHOLD}); tambahkan --ack-large untuk mengeksekusi"
                )));
            }

            if !execute {
                print_organize_plan(&plan, format)?;
                return Ok(EXIT_OK);
            }

            let exec_cfg = ExecutionConfig::default().with_dry_run(false);
            let summary = execute_organize_plan(
                &plan,
                &scanned.entries,
                &exec_cfg,
                &history,
                &ScanControl::new(),
            )?;
            print_execution_summary(&summary, format)?;
            Ok(execution_exit_code(&summary))
        }

        Commands::Dedupe {
            scan: scan_args,
            match_mode,
            priority_folders,
            deprioritized_folders,
            preferred_names,
            avoid_names,
            use_created_time,
            trash,
            execute,
            ack_large,
        } => {
            if execute && !trash {
                return Err(SfoError::InvalidConfig(
                    "--execute pada subcommand dedupe memerlukan --trash".to_owned(),
                ));
            }

            let scanned = run_scan(&scan_args)?;
            let policy = MasterPolicy::default()
                .with_priority_folders(priority_folders)
                .with_deprioritized_folders(deprioritized_folders)
                .with_use_created_time(use_created_time)
                .with_preferred_name_patterns(preferred_names)
                .with_avoid_name_patterns(avoid_names);
            let dedup_cfg = DedupConfig::default()
                .with_match_mode(match_mode.into())
                .with_master_policy(policy);

            let dedup = find_duplicates(
                scanned.entries,
                &dedup_cfg,
                Some(&hash_cache),
                &ScanControl::new(),
            )?;

            if !trash || !execute {
                print_dedup(&dedup, format)?;
                return Ok(if dedup.errors.is_empty() {
                    EXIT_OK
                } else {
                    EXIT_PARTIAL_FAILURE
                });
            }

            let mut targets = Vec::new();
            for group in &dedup.groups {
                for (idx, file) in group.files.iter().enumerate() {
                    if idx != group.master && !group.hardlinks.contains(&idx) {
                        targets.push(file.clone());
                    }
                }
            }

            if targets.len() > LARGE_BATCH_THRESHOLD && !ack_large {
                return Err(SfoError::SafetyViolation(format!(
                    "penghapusan berisi {} berkas (> {LARGE_BATCH_THRESHOLD}); tambahkan --ack-large untuk mengeksekusi",
                    targets.len()
                )));
            }

            let exec_cfg = ExecutionConfig::default().with_dry_run(false);
            let summary = execute_dedup_trash(&targets, &exec_cfg, &history, &ScanControl::new())?;
            print_execution_summary(&summary, format)?;
            Ok(execution_exit_code(&summary))
        }

        Commands::Undo { batch_id, execute } => {
            if !execute {
                let ops = history.get_batch_operations(batch_id)?;
                print_undo_dry_run(batch_id, &ops, format)?;
                return Ok(EXIT_OK);
            }

            let summary = undo_batch(
                &history,
                batch_id,
                &SafetyPolicy::default(),
                &RetryPolicy::default(),
            )?;
            print_undo_summary(&summary, format)?;
            Ok(if summary.failed > 0 {
                EXIT_PARTIAL_FAILURE
            } else {
                EXIT_OK
            })
        }

        Commands::History {
            batch,
            pending,
            clear,
            execute,
        } => {
            if clear {
                if !execute {
                    print_status_message(
                        "dry-run: tambahkan --execute untuk menghapus seluruh riwayat",
                        format,
                    )?;
                    return Ok(EXIT_OK);
                }
                history.clear_history()?;
                print_status_message("seluruh riwayat berhasil dihapus", format)?;
                return Ok(EXIT_OK);
            }

            if pending {
                let ops = history.find_pending_operations()?;
                print_operations(&ops, format)?;
                return Ok(EXIT_OK);
            }

            if let Some(batch_id) = batch {
                let ops = history.get_batch_operations(batch_id)?;
                print_operations(&ops, format)?;
                return Ok(EXIT_OK);
            }

            let batches = history.list_batches()?;
            print_batches(&batches, format)?;
            Ok(EXIT_OK)
        }

        Commands::Schedule { action } => match action {
            ScheduleAction::Install {
                name,
                roots,
                cadence,
                time,
                min_size,
                dedupe,
                execute,
            } => {
                let parsed_cadence = match cadence {
                    CliCadence::Hourly => ScheduleCadence::Hourly,
                    CliCadence::Daily => {
                        let (hour, minute) = parse_hh_mm(&time).map_err(SfoError::InvalidConfig)?;
                        ScheduleCadence::Daily { hour, minute }
                    }
                };
                let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("sfo"));
                let task = ScheduledScanTask {
                    task_name: name,
                    executable: exe,
                    roots,
                    min_size,
                    dedupe,
                    db_dir: Some(db_dir),
                    cadence: parsed_cadence,
                };
                let cron_preview = render_cron_line(&task)?;
                if !execute {
                    print_status_message(
                        &format!(
                            "dry-run jadwal (tambahkan --execute untuk memasang): {cron_preview}"
                        ),
                        format,
                    )?;
                    return Ok(EXIT_OK);
                }
                install_scheduled_scan(&task)?;
                print_status_message(
                    &format!("jadwal '{}' berhasil dipasang", task.task_name),
                    format,
                )?;
                Ok(EXIT_OK)
            }
            ScheduleAction::Uninstall { name, execute } => {
                if !execute {
                    print_status_message(
                        &format!("dry-run: tambahkan --execute untuk menghapus jadwal '{name}'"),
                        format,
                    )?;
                    return Ok(EXIT_OK);
                }
                uninstall_scheduled_scan(&name)?;
                print_status_message(&format!("jadwal '{name}' berhasil dihapus"), format)?;
                Ok(EXIT_OK)
            }
        },

        Commands::Watch {
            dirs,
            target,
            profile,
            approve_profile,
            debounce_ms,
            min_size,
            execute,
        } => {
            let mut cfg = WatchConfig::new(dirs, target, profile);
            cfg.profile_approved_by_user = approve_profile;
            cfg.debounce = Duration::from_millis(debounce_ms);
            cfg.min_size = min_size;
            cfg.dry_run = !execute;

            let history_arc = Arc::new(history);
            let mut watcher = FolderWatcher::new(cfg, history_arc)?;
            print_status_message(
                if execute {
                    "watcher aktif (mode eksekusi)"
                } else {
                    "watcher aktif (mode dry-run; gunakan --execute untuk memindahkan)"
                },
                format,
            )?;
            let control = ScanControl::new();
            watcher.run_until_cancelled(&control, Duration::from_millis(250))?;
            Ok(EXIT_OK)
        }
    }
}

fn run_scan(args: &ScanArgs) -> Result<ScanResult> {
    let filter = ScanFilter::default()
        .with_min_size(args.min_size)
        .with_exclude_patterns(args.exclude.clone())
        .with_extensions(args.extensions.clone())
        .with_include_subfolders(!args.no_subfolders)
        .with_follow_symlinks(args.follow_symlinks);
    let cfg = ScanConfig::new(args.roots.clone()).with_filter(filter);
    scan(&cfg, &ScanControl::new(), None)
}

fn execution_exit_code(summary: &ExecutionSummary) -> u8 {
    if summary.failed > 0 || summary.needs_rescan > 0 {
        EXIT_PARTIAL_FAILURE
    } else {
        EXIT_OK
    }
}

fn default_data_dir() -> PathBuf {
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("sfo");
    }
    #[cfg(unix)]
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(xdg).join("sfo");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".local/share/sfo");
    }
    std::env::temp_dir().join("sfo")
}

fn print_scan(res: &ScanResult, format: OutputFormat) -> Result<()> {
    if let Some(rf) = format.to_report_format() {
        println!("{}", export_scan_report(res, rf)?);
        return Ok(());
    }
    println!(
        "Scan selesai: {} file ({} byte), {} error dilewati",
        res.summary.files_scanned, res.summary.total_bytes, res.summary.skipped_errors
    );
    for w in &res.warnings {
        println!(
            "PERINGATAN [{:?}] {}: {}",
            w.kind,
            w.path.display(),
            w.message
        );
    }
    for e in &res.entries {
        println!("  {} ({} byte)", e.path.display(), e.size);
    }
    Ok(())
}

fn print_dedup(res: &DedupResult, format: OutputFormat) -> Result<()> {
    if let Some(rf) = format.to_report_format() {
        println!("{}", export_dedup_report(res, rf)?);
        return Ok(());
    }
    println!(
        "Duplikat: {} grup, dapat dibebaskan {} byte",
        res.groups.len(),
        res.total_reclaimable_bytes
    );
    for (g_idx, group) in res.groups.iter().enumerate() {
        println!(
            "Grup #{} ({} byte/file, bebas {} byte):",
            g_idx + 1,
            group.size,
            group.reclaimable_bytes()
        );
        for (f_idx, f) in group.files.iter().enumerate() {
            let tag = if f_idx == group.master {
                "master"
            } else if group.hardlinks.contains(&f_idx) {
                "hardlink"
            } else {
                "duplikat"
            };
            println!("  [{tag}] {}", f.path.display());
        }
    }
    Ok(())
}

fn print_organize_plan(plan: &OrganizePlan, format: OutputFormat) -> Result<()> {
    if let Some(rf) = format.to_report_format() {
        println!("{}", export_organize_report(plan, rf)?);
        return Ok(());
    }
    println!(
        "Dry-run organizer: {} rencana pindah, {} konflik, {} dilewati",
        plan.summary.planned_moves, plan.summary.conflicts_resolved, plan.summary.skipped
    );
    for item in &plan.plans {
        let status = match &item.skip_reason {
            Some(r) => format!("dilewati:{r:?}"),
            None if item.conflict_resolved => "konflik".to_owned(),
            None => "pindah".to_owned(),
        };
        println!(
            "  [{status}] {} -> {}",
            item.from.display(),
            item.to.display()
        );
    }
    Ok(())
}

#[derive(Serialize)]
struct ExecRecordOut {
    from: String,
    to: Option<String>,
    outcome: String,
}

#[derive(Serialize)]
struct ExecSummaryOut {
    batch_id: Option<i64>,
    dry_run: bool,
    succeeded: usize,
    skipped: usize,
    needs_rescan: usize,
    failed: usize,
    records: Vec<ExecRecordOut>,
}

fn print_execution_summary(summary: &ExecutionSummary, format: OutputFormat) -> Result<()> {
    match format {
        OutputFormat::Text => {
            println!(
                "Eksekusi selesai (batch={:?}): {} berhasil, {} dilewati, {} perlu scan ulang, {} gagal",
                summary.batch_id, summary.succeeded, summary.skipped, summary.needs_rescan, summary.failed
            );
        }
        OutputFormat::Json => {
            let out = ExecSummaryOut {
                batch_id: summary.batch_id,
                dry_run: summary.dry_run,
                succeeded: summary.succeeded,
                skipped: summary.skipped,
                needs_rescan: summary.needs_rescan,
                failed: summary.failed,
                records: summary
                    .records
                    .iter()
                    .map(|r| ExecRecordOut {
                        from: r.from.to_string_lossy().into_owned(),
                        to: r.to.as_ref().map(|p| p.to_string_lossy().into_owned()),
                        outcome: format!("{:?}", r.outcome),
                    })
                    .collect(),
            };
            println!("{}", serde_json::to_string_pretty(&out)?);
        }
        OutputFormat::Csv => {
            let mut csv = String::from("from,to,outcome\n");
            for r in &summary.records {
                let _ = writeln!(
                    csv,
                    "{},{},{}",
                    csv_escape(&r.from.to_string_lossy()),
                    csv_escape(
                        &r.to
                            .as_ref()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    ),
                    csv_escape(&format!("{:?}", r.outcome))
                );
            }
            print!("{csv}");
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct BatchOut {
    id: i64,
    created_at: i64,
    kind: String,
    summary: Option<String>,
}

fn print_batches(batches: &[BatchRecord], format: OutputFormat) -> Result<()> {
    match format {
        OutputFormat::Text => {
            println!("Total batch: {}", batches.len());
            for b in batches {
                println!(
                    "  #{} [{:?}] ts={} {}",
                    b.id,
                    b.kind,
                    b.created_at,
                    b.summary.as_deref().unwrap_or("")
                );
            }
        }
        OutputFormat::Json => {
            let rows: Vec<BatchOut> = batches
                .iter()
                .map(|b| BatchOut {
                    id: b.id,
                    created_at: b.created_at,
                    kind: b.kind.as_str().to_owned(),
                    summary: b.summary.clone(),
                })
                .collect();
            println!("{}", serde_json::to_string_pretty(&rows)?);
        }
        OutputFormat::Csv => {
            let mut csv = String::from("id,created_at,kind,summary\n");
            for b in batches {
                let _ = writeln!(
                    csv,
                    "{},{},{},{}",
                    b.id,
                    b.created_at,
                    b.kind.as_str(),
                    csv_escape(b.summary.as_deref().unwrap_or(""))
                );
            }
            print!("{csv}");
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct OpOut {
    id: i64,
    batch_id: i64,
    timestamp: i64,
    op: String,
    from: String,
    to: Option<String>,
    status: String,
    error: Option<String>,
}

fn print_operations(ops: &[OperationLog], format: OutputFormat) -> Result<()> {
    match format {
        OutputFormat::Text => {
            println!("Total operasi: {}", ops.len());
            for o in ops {
                println!(
                    "  #{} [{}] {} {} -> {} {}",
                    o.id,
                    o.status.as_str(),
                    o.op.as_str(),
                    o.from.display(),
                    o.to.as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "-".to_owned()),
                    o.error.as_deref().unwrap_or("")
                );
            }
        }
        OutputFormat::Json => {
            let rows: Vec<OpOut> = ops
                .iter()
                .map(|o| OpOut {
                    id: o.id,
                    batch_id: o.batch_id,
                    timestamp: o.timestamp,
                    op: o.op.as_str().to_owned(),
                    from: o.from.to_string_lossy().into_owned(),
                    to: o.to.as_ref().map(|p| p.to_string_lossy().into_owned()),
                    status: o.status.as_str().to_owned(),
                    error: o.error.clone(),
                })
                .collect();
            println!("{}", serde_json::to_string_pretty(&rows)?);
        }
        OutputFormat::Csv => {
            let mut csv = String::from("id,batch_id,timestamp,op,from,to,status,error\n");
            for o in ops {
                let _ = writeln!(
                    csv,
                    "{},{},{},{},{},{},{},{}",
                    o.id,
                    o.batch_id,
                    o.timestamp,
                    o.op.as_str(),
                    csv_escape(&o.from.to_string_lossy()),
                    csv_escape(
                        &o.to
                            .as_ref()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    ),
                    o.status.as_str(),
                    csv_escape(o.error.as_deref().unwrap_or(""))
                );
            }
            print!("{csv}");
        }
    }
    Ok(())
}

fn print_undo_dry_run(batch_id: i64, ops: &[OperationLog], format: OutputFormat) -> Result<()> {
    let candidates: Vec<&OperationLog> =
        ops.iter().filter(|o| o.status == OpStatus::Done).collect();
    match format {
        OutputFormat::Text => {
            println!(
                "Dry-run undo batch #{batch_id}: {} operasi siap dibatalkan (tambahkan --execute untuk menjalankan)",
                candidates.len()
            );
            for o in candidates {
                println!(
                    "  [{}] {} -> {}",
                    o.op.as_str(),
                    o.to.as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "-".to_owned()),
                    o.from.display()
                );
            }
        }
        OutputFormat::Json | OutputFormat::Csv => {
            let owned: Vec<OperationLog> = candidates.into_iter().cloned().collect();
            print_operations(&owned, format)?;
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct UndoOut {
    batch_id: i64,
    total_candidates: usize,
    undone: usize,
    skipped: usize,
    failed: usize,
}

fn print_undo_summary(summary: &UndoSummary, format: OutputFormat) -> Result<()> {
    match format {
        OutputFormat::Text => {
            println!(
                "Undo batch #{}: {} berhasil, {} dilewati, {} gagal",
                summary.batch_id, summary.undone, summary.skipped, summary.failed
            );
        }
        OutputFormat::Json => {
            let out = UndoOut {
                batch_id: summary.batch_id,
                total_candidates: summary.total_candidates,
                undone: summary.undone,
                skipped: summary.skipped,
                failed: summary.failed,
            };
            println!("{}", serde_json::to_string_pretty(&out)?);
        }
        OutputFormat::Csv => {
            println!(
                "batch_id,total_candidates,undone,skipped,failed\n{},{},{},{},{}",
                summary.batch_id,
                summary.total_candidates,
                summary.undone,
                summary.skipped,
                summary.failed
            );
        }
    }
    Ok(())
}

fn print_status_message(msg: &str, format: OutputFormat) -> Result<()> {
    match format {
        OutputFormat::Text => println!("{msg}"),
        OutputFormat::Json => {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({ "message": msg }))?
            );
        }
        OutputFormat::Csv => {
            println!("message\n{}", csv_escape(msg));
        }
    }
    Ok(())
}

fn csv_escape(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        let escaped = field.replace('"', "\"\"");
        format!("\"{escaped}\"")
    } else {
        field.to_owned()
    }
}
