//! Penjadwalan scan rutin untuk cron (Linux/macOS) dan Task Scheduler (Windows) (T11.1).

#[cfg(unix)]
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
#[cfg(unix)]
use std::process::Stdio;

use serde::{Deserialize, Serialize};

use crate::error::{Result, SfoError};
use crate::safety::SystemBlacklist;

/// Hari dalam seminggu untuk jadwal mingguan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weekday {
    Sun,
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
}

impl Weekday {
    fn cron_number(self) -> u8 {
        match self {
            Self::Sun => 0,
            Self::Mon => 1,
            Self::Tue => 2,
            Self::Wed => 3,
            Self::Thu => 4,
            Self::Fri => 5,
            Self::Sat => 6,
        }
    }

    fn windows_day(self) -> &'static str {
        match self {
            Self::Sun => "SUN",
            Self::Mon => "MON",
            Self::Tue => "TUE",
            Self::Wed => "WED",
            Self::Thu => "THU",
            Self::Fri => "FRI",
            Self::Sat => "SAT",
        }
    }
}

/// Frekuensi eksekusi scan rutin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScheduleCadence {
    /// Setiap jam pada menit ke-0.
    Hourly,
    /// Setiap hari pada jam & menit tertentu (24 jam).
    Daily { hour: u8, minute: u8 },
    /// Setiap minggu pada hari, jam, dan menit tertentu.
    Weekly {
        weekday: Weekday,
        hour: u8,
        minute: u8,
    },
    /// Ekspresi cron 5-kolom (khusus Unix cron).
    Cron(String),
}

impl ScheduleCadence {
    /// Memvalidasi nilai jam/menit atau format 5-kolom cron.
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Hourly => Ok(()),
            Self::Daily { hour, minute } | Self::Weekly { hour, minute, .. } => {
                if *hour > 23 || *minute > 59 {
                    return Err(SfoError::InvalidConfig(format!(
                        "waktu jadwal tidak valid: {hour:02}:{minute:02}"
                    )));
                }
                Ok(())
            }
            Self::Cron(expr) => {
                let fields: Vec<&str> = expr.split_whitespace().collect();
                if fields.len() != 5 {
                    return Err(SfoError::InvalidConfig(format!(
                        "ekspresi cron harus terdiri dari 5 kolom, ditemukan {}",
                        fields.len()
                    )));
                }
                if expr.contains(['\n', '\r']) {
                    return Err(SfoError::InvalidConfig(
                        "ekspresi cron tidak boleh mengandung baris baru".to_owned(),
                    ));
                }
                Ok(())
            }
        }
    }

    /// Menghasilkan ekspresi cron 5-kolom.
    pub fn to_cron_expr(&self) -> Result<String> {
        self.validate()?;
        Ok(match self {
            Self::Hourly => "0 * * * *".to_owned(),
            Self::Daily { hour, minute } => format!("{minute} {hour} * * *"),
            Self::Weekly {
                weekday,
                hour,
                minute,
            } => format!("{minute} {hour} * * {}", weekday.cron_number()),
            Self::Cron(expr) => expr.trim().to_owned(),
        })
    }
}

/// Definisi tugas scan terjadwal (selalu bersifat read-only `sfo scan`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduledScanTask {
    /// Nama tugas unik (`a-z`, `A-Z`, `0-9`, `-`, `_`).
    pub task_name: String,
    /// Path menuju binary CLI `sfo`.
    pub executable: PathBuf,
    /// Folder yang akan dipindai secara berkala.
    pub roots: Vec<PathBuf>,
    /// Batas ukuran minimum dalam byte.
    pub min_size: u64,
    /// Sertakan deteksi duplikat (`--dedupe`).
    pub dedupe: bool,
    /// Direktori database opsional (`--db-dir`).
    pub db_dir: Option<PathBuf>,
    /// Jadwal eksekusi.
    pub cadence: ScheduleCadence,
}

impl ScheduledScanTask {
    /// Memvalidasi seluruh parameter tugas terjadwal termasuk keamanan blacklist folder.
    pub fn validate(&self) -> Result<()> {
        validate_task_name(&self.task_name)?;
        self.cadence.validate()?;

        if self.roots.is_empty() {
            return Err(SfoError::InvalidConfig(
                "minimal satu folder harus dipilih untuk jadwal scan".to_owned(),
            ));
        }

        let blacklist = SystemBlacklist::default();
        for root in &self.roots {
            if let Ok(true) = blacklist.is_blacklisted(root) {
                return Err(SfoError::SafetyViolation(
                    "folder sistem yang dilindungi tidak boleh dijadwalkan".to_owned(),
                ));
            }
        }

        Ok(())
    }
}

/// Memvalidasi nama tugas agar aman dipakai di crontab marker dan Windows Task Scheduler.
pub fn validate_task_name(name: &str) -> Result<()> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(SfoError::InvalidConfig(
            "nama jadwal harus 1–64 karakter".to_owned(),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(SfoError::InvalidConfig(
            "nama jadwal hanya boleh berisi huruf, angka, '-' dan '_'".to_owned(),
        ));
    }
    Ok(())
}

/// Menghasilkan baris crontab lengkap beserta penanda `# sfo-managed:<task_name>`.
pub fn render_cron_line(task: &ScheduledScanTask) -> Result<String> {
    task.validate()?;
    let expr = task.cadence.to_cron_expr()?;

    let mut parts = Vec::new();
    parts.push(posix_quote(&task.executable.to_string_lossy()));
    if let Some(db) = &task.db_dir {
        parts.push("--db-dir".to_owned());
        parts.push(posix_quote(&db.to_string_lossy()));
    }
    parts.push("scan".to_owned());
    for root in &task.roots {
        parts.push(posix_quote(&root.to_string_lossy()));
    }
    parts.push("--min-size".to_owned());
    parts.push(task.min_size.to_string());
    if task.dedupe {
        parts.push("--dedupe".to_owned());
    }

    Ok(format!(
        "{expr} {} # sfo-managed:{}",
        parts.join(" "),
        task.task_name.trim()
    ))
}

/// Menggabungkan atau memperbarui satu entri `sfo` di dalam isi crontab yang sudah ada.
pub fn merge_crontab_entry(existing: &str, task: &ScheduledScanTask) -> Result<String> {
    let new_line = render_cron_line(task)?;
    let cleaned = remove_crontab_entry(existing, &task.task_name)?;
    let mut out = cleaned;
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&new_line);
    out.push('\n');
    Ok(out)
}

/// Menghapus entri crontab milik `task_name` tanpa menyentuh entri pengguna lain.
pub fn remove_crontab_entry(existing: &str, task_name: &str) -> Result<String> {
    validate_task_name(task_name)?;
    let marker = format!("# sfo-managed:{}", task_name.trim());
    let kept: Vec<&str> = existing
        .lines()
        .filter(|line| !line.contains(&marker))
        .collect();
    if kept.is_empty() {
        Ok(String::new())
    } else {
        Ok(format!("{}\n", kept.join("\n")))
    }
}

/// Membangun argumen `schtasks.exe /Create` untuk Windows Task Scheduler (T11.1).
pub fn build_windows_schtasks_create_args(task: &ScheduledScanTask) -> Result<Vec<String>> {
    task.validate()?;
    let full_name = format!("SFO\\{}", task.task_name.trim());
    let command_line = build_windows_command_line(task);

    let mut args = vec![
        "/Create".to_owned(),
        "/TN".to_owned(),
        full_name,
        "/TR".to_owned(),
        command_line,
        "/F".to_owned(),
    ];

    match &task.cadence {
        ScheduleCadence::Hourly => {
            args.push("/SC".to_owned());
            args.push("HOURLY".to_owned());
        }
        ScheduleCadence::Daily { hour, minute } => {
            args.push("/SC".to_owned());
            args.push("DAILY".to_owned());
            args.push("/ST".to_owned());
            args.push(format!("{hour:02}:{minute:02}"));
        }
        ScheduleCadence::Weekly {
            weekday,
            hour,
            minute,
        } => {
            args.push("/SC".to_owned());
            args.push("WEEKLY".to_owned());
            args.push("/D".to_owned());
            args.push(weekday.windows_day().to_owned());
            args.push("/ST".to_owned());
            args.push(format!("{hour:02}:{minute:02}"));
        }
        ScheduleCadence::Cron(_) => {
            return Err(SfoError::InvalidConfig(
                "Windows Task Scheduler tidak mendukung ekspresi cron kustom; gunakan Hourly, Daily, atau Weekly".to_owned(),
            ));
        }
    }

    Ok(args)
}

/// Membangun argumen `schtasks.exe /Delete` untuk menghapus jadwal Windows.
pub fn build_windows_schtasks_delete_args(task_name: &str) -> Result<Vec<String>> {
    validate_task_name(task_name)?;
    Ok(vec![
        "/Delete".to_owned(),
        "/TN".to_owned(),
        format!("SFO\\{}", task_name.trim()),
        "/F".to_owned(),
    ])
}

/// Memasang jadwal scan pada sistem operasi saat ini (`crontab` di Unix, `schtasks` di Windows).
pub fn install_scheduled_scan(task: &ScheduledScanTask) -> Result<()> {
    #[cfg(unix)]
    {
        let current = read_unix_crontab()?;
        let updated = merge_crontab_entry(&current, task)?;
        write_unix_crontab(&updated)
    }

    #[cfg(windows)]
    {
        let args = build_windows_schtasks_create_args(task)?;
        run_schtasks(&args)
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = task;
        Err(SfoError::InvalidConfig(
            "penjadwalan OS tidak didukung pada platform ini".to_owned(),
        ))
    }
}

/// Menghapus jadwal scan dari sistem operasi saat ini.
pub fn uninstall_scheduled_scan(task_name: &str) -> Result<()> {
    #[cfg(unix)]
    {
        let current = read_unix_crontab()?;
        let updated = remove_crontab_entry(&current, task_name)?;
        write_unix_crontab(&updated)
    }

    #[cfg(windows)]
    {
        let args = build_windows_schtasks_delete_args(task_name)?;
        run_schtasks(&args)
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = task_name;
        Err(SfoError::InvalidConfig(
            "penjadwalan OS tidak didukung pada platform ini".to_owned(),
        ))
    }
}

fn posix_quote(input: &str) -> String {
    let escaped = input.replace('\'', "'\\''");
    format!("'{escaped}'")
}

fn windows_quote(input: &str) -> String {
    let escaped = input.replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn build_windows_command_line(task: &ScheduledScanTask) -> String {
    let mut parts = Vec::new();
    parts.push(windows_quote(&task.executable.to_string_lossy()));
    if let Some(db) = &task.db_dir {
        parts.push("--db-dir".to_owned());
        parts.push(windows_quote(&db.to_string_lossy()));
    }
    parts.push("scan".to_owned());
    for root in &task.roots {
        parts.push(windows_quote(&root.to_string_lossy()));
    }
    parts.push("--min-size".to_owned());
    parts.push(task.min_size.to_string());
    if task.dedupe {
        parts.push("--dedupe".to_owned());
    }
    parts.join(" ")
}

#[cfg(unix)]
fn read_unix_crontab() -> Result<String> {
    let output = Command::new("crontab").arg("-l").output()?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        // `crontab -l` mengembalikan status non-zero jika pengguna belum punya crontab sama sekali.
        let stderr = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
        if stderr.contains("no crontab") {
            Ok(String::new())
        } else {
            Err(SfoError::Io(std::io::Error::other(format!(
                "gagal membaca crontab: {}",
                String::from_utf8_lossy(&output.stderr)
            ))))
        }
    }
}

#[cfg(unix)]
fn write_unix_crontab(contents: &str) -> Result<()> {
    let mut child = Command::new("crontab")
        .arg("-")
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(contents.as_bytes())?;
    }

    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(SfoError::Io(std::io::Error::other(format!(
            "gagal menyimpan crontab: {}",
            String::from_utf8_lossy(&output.stderr)
        ))));
    }
    Ok(())
}

#[cfg(windows)]
fn run_schtasks(args: &[String]) -> Result<()> {
    let output = Command::new("schtasks").args(args).output()?;
    if !output.status.success() {
        return Err(SfoError::Io(std::io::Error::other(format!(
            "schtasks gagal: {}",
            String::from_utf8_lossy(&output.stderr)
        ))));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_task(cadence: ScheduleCadence) -> ScheduledScanTask {
        ScheduledScanTask {
            task_name: "downloads_daily".to_owned(),
            executable: PathBuf::from("/usr/local/bin/sfo"),
            roots: vec![PathBuf::from("/home/user/My Downloads")],
            min_size: 1_048_576,
            dedupe: true,
            db_dir: None,
            cadence,
        }
    }

    #[test]
    fn cron_merge_replaces_existing_marker_and_preserves_other_jobs() {
        let existing = "0 1 * * * /usr/bin/backup\n0 2 * * * '/old' scan '/tmp' # sfo-managed:downloads_daily\n";
        let task = sample_task(ScheduleCadence::Daily {
            hour: 9,
            minute: 30,
        });
        let merged = merge_crontab_entry(existing, &task).unwrap();

        assert!(merged.contains("/usr/bin/backup"));
        assert!(!merged.contains("'/old'"));
        assert!(merged.contains("30 9 * * * '/usr/local/bin/sfo' scan '/home/user/My Downloads' --min-size 1048576 --dedupe # sfo-managed:downloads_daily"));

        let removed = remove_crontab_entry(&merged, "downloads_daily").unwrap();
        assert_eq!(removed, "0 1 * * * /usr/bin/backup\n");
    }

    #[test]
    fn windows_schtasks_args_are_generated_cleanly() {
        let task = ScheduledScanTask {
            task_name: "weekly_media".to_owned(),
            executable: PathBuf::from(r"C:\Program Files\SFO\sfo.exe"),
            roots: vec![PathBuf::from(r"D:\Photos")],
            min_size: 0,
            dedupe: false,
            db_dir: None,
            cadence: ScheduleCadence::Weekly {
                weekday: Weekday::Sun,
                hour: 20,
                minute: 0,
            },
        };
        let args = build_windows_schtasks_create_args(&task).unwrap();
        assert!(args.contains(&"SFO\\weekly_media".to_owned()));
        assert!(args.contains(&"WEEKLY".to_owned()));
        assert!(args.contains(&"SUN".to_owned()));
        assert!(args.contains(&"20:00".to_owned()));
    }
}
