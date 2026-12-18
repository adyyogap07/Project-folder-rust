//! Modul ekspor laporan CSV dan JSON untuk hasil scan, duplikat, dan organizer (T6.1).

use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::dedup::DedupResult;
use crate::error::Result;
use crate::model::FileKind;
use crate::organizer::OrganizePlan;
use crate::scanner::{ScanResult, ScanSummary};

/// Format ekspor laporan yang didukung.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReportFormat {
    Csv,
    Json,
}

/// Representasi satu baris laporan hasil scan untuk serialisasi JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanReportRow {
    pub path: String,
    pub size: u64,
    pub modified_unix: i64,
    pub kind: FileKind,
    pub device: u64,
    pub inode: u64,
}

/// Dokumen laporan JSON hasil scan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanReport {
    pub summary: ScanSummary,
    pub files: Vec<ScanReportRow>,
}

/// Representasi satu berkas di dalam laporan duplikat.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DedupReportRow {
    pub group_index: usize,
    pub hash: String,
    pub size: u64,
    pub reclaimable_bytes: u64,
    pub role: String,
    pub path: String,
}

/// Dokumen laporan JSON hasil deteksi duplikat.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DedupReport {
    pub total_groups: usize,
    pub total_reclaimable_bytes: u64,
    pub cancelled: bool,
    pub entries: Vec<DedupReportRow>,
}

/// Representasi satu baris rencana organizer untuk laporan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizeReportRow {
    pub from: String,
    pub to: String,
    pub rule_id: String,
    pub conflict_resolved: bool,
    pub skip_reason: Option<String>,
}

/// Dokumen laporan JSON hasil rencana organizer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganizeReport {
    pub target_root: String,
    pub planned_moves: usize,
    pub conflicts_resolved: usize,
    pub skipped: usize,
    pub plans: Vec<OrganizeReportRow>,
}

/// Mengekspor `ScanResult` ke string CSV atau JSON.
pub fn export_scan_report(result: &ScanResult, format: ReportFormat) -> Result<String> {
    match format {
        ReportFormat::Csv => Ok(export_scan_csv(result)),
        ReportFormat::Json => {
            let files = result
                .entries
                .iter()
                .map(|e| ScanReportRow {
                    path: e.path.to_string_lossy().into_owned(),
                    size: e.size,
                    modified_unix: system_time_secs(e.modified),
                    kind: e.kind,
                    device: e.file_id.device,
                    inode: e.file_id.inode,
                })
                .collect();
            let report = ScanReport {
                summary: result.summary.clone(),
                files,
            };
            Ok(serde_json::to_string_pretty(&report)?)
        }
    }
}

/// Mengekspor `DedupResult` ke string CSV atau JSON.
pub fn export_dedup_report(result: &DedupResult, format: ReportFormat) -> Result<String> {
    let mut rows = Vec::new();
    for (g_idx, group) in result.groups.iter().enumerate() {
        let hash_hex = encode_hex(&group.hash);
        let reclaimable = group.reclaimable_bytes();
        for (f_idx, file) in group.files.iter().enumerate() {
            let role = if f_idx == group.master {
                "master"
            } else if group.hardlinks.contains(&f_idx) {
                "hardlink"
            } else {
                "duplicate"
            };
            rows.push(DedupReportRow {
                group_index: g_idx,
                hash: hash_hex.clone(),
                size: group.size,
                reclaimable_bytes: reclaimable,
                role: role.to_owned(),
                path: file.path.to_string_lossy().into_owned(),
            });
        }
    }

    match format {
        ReportFormat::Csv => Ok(dedup_rows_to_csv(&rows)),
        ReportFormat::Json => {
            let report = DedupReport {
                total_groups: result.groups.len(),
                total_reclaimable_bytes: result.total_reclaimable_bytes,
                cancelled: result.cancelled,
                entries: rows,
            };
            Ok(serde_json::to_string_pretty(&report)?)
        }
    }
}

/// Mengekspor `OrganizePlan` ke string CSV atau JSON.
pub fn export_organize_report(plan: &OrganizePlan, format: ReportFormat) -> Result<String> {
    let rows: Vec<OrganizeReportRow> = plan
        .plans
        .iter()
        .map(|p| OrganizeReportRow {
            from: p.from.to_string_lossy().into_owned(),
            to: p.to.to_string_lossy().into_owned(),
            rule_id: p.rule_id.clone(),
            conflict_resolved: p.conflict_resolved,
            skip_reason: p.skip_reason.as_ref().map(|r| format!("{r:?}")),
        })
        .collect();

    match format {
        ReportFormat::Csv => Ok(organize_rows_to_csv(&rows)),
        ReportFormat::Json => {
            let report = OrganizeReport {
                target_root: plan.target_root.to_string_lossy().into_owned(),
                planned_moves: plan.summary.planned_moves,
                conflicts_resolved: plan.summary.conflicts_resolved,
                skipped: plan.summary.skipped,
                plans: rows,
            };
            Ok(serde_json::to_string_pretty(&report)?)
        }
    }
}

/// Menulis isi laporan ke berkas tujuan di disk.
pub fn write_report_file(path: &Path, contents: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::write(path, contents.as_bytes())?;
    Ok(())
}

fn export_scan_csv(result: &ScanResult) -> String {
    let mut out = String::from("path,size,modified_unix,kind,device,inode\n");
    for entry in &result.entries {
        let path_str = entry.path.to_string_lossy();
        let _ = writeln!(
            out,
            "{},{},{},{:?},{},{}",
            csv_escape(&path_str),
            entry.size,
            system_time_secs(entry.modified),
            entry.kind,
            entry.file_id.device,
            entry.file_id.inode,
        );
    }
    out
}

fn dedup_rows_to_csv(rows: &[DedupReportRow]) -> String {
    let mut out = String::from("group_index,hash,size,reclaimable_bytes,role,path\n");
    for row in rows {
        let _ = writeln!(
            out,
            "{},{},{},{},{},{}",
            row.group_index,
            csv_escape(&row.hash),
            row.size,
            row.reclaimable_bytes,
            csv_escape(&row.role),
            csv_escape(&row.path),
        );
    }
    out
}

fn organize_rows_to_csv(rows: &[OrganizeReportRow]) -> String {
    let mut out = String::from("from,to,rule_id,conflict_resolved,skip_reason\n");
    for row in rows {
        let _ = writeln!(
            out,
            "{},{},{},{},{}",
            csv_escape(&row.from),
            csv_escape(&row.to),
            csv_escape(&row.rule_id),
            row.conflict_resolved,
            csv_escape(row.skip_reason.as_deref().unwrap_or("")),
        );
    }
    out
}

/// Melakukan escaping RFC-4180 untuk satu sel CSV.
fn csv_escape(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        let escaped = field.replace('"', "\"\"");
        format!("\"{escaped}\"")
    } else {
        field.to_owned()
    }
}

fn system_time_secs(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_escape_quotes_commas_and_double_quotes() {
        assert_eq!(csv_escape("simple.txt"), "simple.txt");
        assert_eq!(csv_escape("a, \"b\".txt"), "\"a, \"\"b\"\".txt\"");
    }
}
