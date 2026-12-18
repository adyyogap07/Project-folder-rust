//! Pembuat `MovePlan`, deteksi konflik nama (`_1`, `_2`), dan mode dry-run (T3.5, T3.6, T3.7).

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::error::{Result, SfoError};
use crate::model::FileEntry;
use crate::organizer::rules::OrganizerRules;
use crate::organizer::template::{
    render_template, truncate_utf8_bytes, TemplateContext, MAX_COMPONENT_BYTES,
};

/// Alasan berkas dilewati dalam rencana organizer (T3.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkipReason {
    /// Berkas sudah berada di lokasi tujuan yang sama.
    AlreadyInPlace,
    /// Template tidak menghasilkan path tujuan yang valid.
    EmptyDestination,
    /// Path hasil keluar dari `target_root` (dicegah anti path traversal).
    PathTraversalBlocked,
    /// Berkas tidak memiliki nama file yang valid.
    MissingFileName,
}

/// Rencana pemindahan satu berkas (sesuai DESAIN.md bagian 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovePlan {
    /// Path berkas asal.
    pub from: PathBuf,
    /// Path tujuan yang direncanakan.
    pub to: PathBuf,
    /// Identitas aturan yang menghasilkan rencana ini.
    pub rule_id: String,
    /// `true` jika sufiks `_1`, `_2`, dst. ditambahkan untuk menghindari penimpaan (T3.6).
    pub conflict_resolved: bool,
    /// `Some(...)` bila berkas ini dilewati.
    pub skip_reason: Option<SkipReason>,
}

impl MovePlan {
    /// Mengembalikan `true` jika rencana ini akan memindahkan berkas (tidak dilewati).
    pub fn is_active(&self) -> bool {
        self.skip_reason.is_none()
    }
}

/// Ringkasan hasil dry-run organizer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DryRunSummary {
    pub total: usize,
    pub planned_moves: usize,
    pub conflicts_resolved: usize,
    pub skipped: usize,
}

/// Hasil lengkap dry-run organizer tanpa menyentuh sistem berkas (T3.7).
#[derive(Debug, Clone)]
pub struct OrganizePlan {
    pub target_root: PathBuf,
    pub plans: Vec<MovePlan>,
    pub summary: DryRunSummary,
}

/// Menghasilkan rencana pemindahan (`OrganizePlan`) dalam mode dry-run (tanpa eksekusi).
///
/// Menjamin:
/// - Tidak ada berkas yang diubah atau ditimpa.
/// - Setiap konflik nama (baik dengan berkas yang sudah ada di disk maupun dengan
///   berkas lain di batch yang sama) diselesaikan dengan sufiks `_1`, `_2`, dst.
/// - Seluruh path tujuan tetap berada di dalam `target_root`.
pub fn build_plan(
    entries: &[FileEntry],
    target_root: &Path,
    rules: &OrganizerRules,
) -> Result<OrganizePlan> {
    if target_root.as_os_str().is_empty() {
        return Err(SfoError::InvalidConfig(
            "folder tujuan organizer tidak boleh kosong".to_owned(),
        ));
    }

    let template = rules.effective_template();
    let default_rule_id = rules.rule_id();
    let compiled_regexes: Vec<(String, Regex, String)> = rules
        .regex_rules
        .iter()
        .map(|rule| {
            let re = Regex::new(&rule.pattern).map_err(|err| {
                SfoError::InvalidConfig(format!("pola regex tidak valid '{}': {err}", rule.pattern))
            })?;
            Ok((rule.id.clone(), re, rule.target_template.clone()))
        })
        .collect::<Result<Vec<_>>>()?;

    let mut reserved_keys: HashSet<String> = HashSet::new();
    let mut plans = Vec::with_capacity(entries.len());
    let mut planned_moves = 0usize;
    let mut conflicts_resolved = 0usize;
    let mut skipped = 0usize;

    for entry in entries {
        let Some(raw_name) = entry.path.file_name() else {
            skipped += 1;
            plans.push(MovePlan {
                from: entry.path.clone(),
                to: entry.path.clone(),
                rule_id: default_rule_id.clone(),
                conflict_resolved: false,
                skip_reason: Some(SkipReason::MissingFileName),
            });
            continue;
        };

        let name = raw_name.to_string_lossy().into_owned();
        let ext = entry
            .path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_else(|| "no_ext".to_owned());

        let kind = rules.categories.classify(&entry.path);
        let category = rules.categories.folder_name(kind).to_owned();
        let date = rules.extract_date(entry);

        let ctx = TemplateContext {
            year: date.year_string(),
            month: date.month_string(),
            day: date.day_string(),
            ext,
            name: name.clone(),
            category,
        };

        let (active_template, active_rule_id) =
            match_regex_template(&name, &compiled_regexes, &template, &default_rule_id);

        let Some(relative_dst) = render_template(&active_template, &ctx) else {
            skipped += 1;
            plans.push(MovePlan {
                from: entry.path.clone(),
                to: entry.path.clone(),
                rule_id: active_rule_id,
                conflict_resolved: false,
                skip_reason: Some(SkipReason::EmptyDestination),
            });
            continue;
        };

        // Validasi defensif tambahan bahwa path relatif tidak mengandung ParentDir/RootDir.
        if !is_strictly_relative(&relative_dst) {
            skipped += 1;
            plans.push(MovePlan {
                from: entry.path.clone(),
                to: entry.path.clone(),
                rule_id: active_rule_id,
                conflict_resolved: false,
                skip_reason: Some(SkipReason::PathTraversalBlocked),
            });
            continue;
        }

        let desired_dst = target_root.join(&relative_dst);

        // Jika sumber sudah berada di tujuan yang persis sama, lewati dan reservasi path-nya.
        if paths_match_platform(&entry.path, &desired_dst) {
            reserved_keys.insert(conflict_key(&desired_dst));
            skipped += 1;
            plans.push(MovePlan {
                from: entry.path.clone(),
                to: desired_dst,
                rule_id: active_rule_id,
                conflict_resolved: false,
                skip_reason: Some(SkipReason::AlreadyInPlace),
            });
            continue;
        }

        let (final_dst, conflict_resolved) = resolve_conflict(&desired_dst, &mut reserved_keys);
        if conflict_resolved {
            conflicts_resolved += 1;
        }
        planned_moves += 1;

        plans.push(MovePlan {
            from: entry.path.clone(),
            to: final_dst,
            rule_id: active_rule_id,
            conflict_resolved,
            skip_reason: None,
        });
    }

    let summary = DryRunSummary {
        total: entries.len(),
        planned_moves,
        conflicts_resolved,
        skipped,
    };

    tracing::info!(
        total = summary.total,
        planned_moves = summary.planned_moves,
        conflicts_resolved = summary.conflicts_resolved,
        skipped = summary.skipped,
        "dry-run organizer selesai"
    );

    Ok(OrganizePlan {
        target_root: target_root.to_path_buf(),
        plans,
        summary,
    })
}

fn match_regex_template(
    file_name: &str,
    compiled: &[(String, Regex, String)],
    fallback_template: &str,
    fallback_rule_id: &str,
) -> (String, String) {
    for (id, re, target_template) in compiled {
        if let Some(caps) = re.captures(file_name) {
            let mut expanded = String::new();
            caps.expand(target_template, &mut expanded);
            return (expanded, format!("regex:{id}"));
        }
    }
    (fallback_template.to_owned(), fallback_rule_id.to_owned())
}

fn is_strictly_relative(path: &Path) -> bool {
    !path.is_absolute() && path.components().all(|c| matches!(c, Component::Normal(_)))
}

fn resolve_conflict(desired: &Path, reserved_keys: &mut HashSet<String>) -> (PathBuf, bool) {
    let desired_key = conflict_key(desired);
    if !reserved_keys.contains(&desired_key) && !desired.exists() {
        reserved_keys.insert(desired_key);
        return (desired.to_path_buf(), false);
    }

    let parent = desired.parent().unwrap_or_else(|| Path::new(""));
    let file_name = desired
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_owned());

    let (stem, ext_with_dot) = split_stem_and_ext(&file_name);

    let mut counter: u64 = 1;
    loop {
        let suffix = format!("_{counter}");
        let candidate_name = build_bounded_suffixed_name(stem, &suffix, ext_with_dot);
        let candidate = parent.join(candidate_name);
        let key = conflict_key(&candidate);
        if !reserved_keys.contains(&key) && !candidate.exists() {
            reserved_keys.insert(key);
            return (candidate, true);
        }
        counter = counter.saturating_add(1);
    }
}

fn split_stem_and_ext(file_name: &str) -> (&str, &str) {
    if let Some(dot_idx) = file_name.rfind('.') {
        if dot_idx > 0 {
            return (&file_name[..dot_idx], &file_name[dot_idx..]);
        }
    }
    (file_name, "")
}

fn build_bounded_suffixed_name(stem: &str, suffix: &str, ext_with_dot: &str) -> String {
    let fixed_len = suffix.len().saturating_add(ext_with_dot.len());
    if fixed_len >= MAX_COMPONENT_BYTES {
        let fallback = format!("{suffix}{ext_with_dot}");
        return truncate_utf8_bytes(&fallback, MAX_COMPONENT_BYTES);
    }
    let max_stem = MAX_COMPONENT_BYTES - fixed_len;
    let bounded_stem = truncate_utf8_bytes(stem, max_stem);
    format!("{bounded_stem}{suffix}{ext_with_dot}")
}

/// Kunci perbandingan konflik path sesuai case sensitivity OS (DESAIN.md bagian 13):
/// - Windows & macOS: case-insensitive (default)
/// - Linux/Unix lain: case-sensitive
fn conflict_key(path: &Path) -> String {
    let joined = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/");
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        joined.to_ascii_lowercase()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        joined
    }
}

fn paths_match_platform(a: &Path, b: &Path) -> bool {
    conflict_key(a) == conflict_key(b)
}
