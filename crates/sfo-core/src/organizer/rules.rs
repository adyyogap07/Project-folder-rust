//! Aturan organizer berbasis kategori, tanggal, dan template kustom (T3.2).

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use exif::{In, Tag, Value};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::error::{Result, SfoError};
use crate::model::{FileEntry, FileKind};
use crate::organizer::category::CategoryMap;

/// Sumber timestamp untuk aturan tanggal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DateSource {
    /// Waktu modifikasi berkas (`mtime`, default).
    #[default]
    Modified,
    /// Waktu pembuatan berkas (`ctime`/`birthtime`), jatuh kembali ke `Modified` jika tidak tersedia.
    Created,
    /// Tanggal pengambilan foto dari metadata EXIF gambar (T3.9), jatuh kembali ke `Modified` bila tidak ada.
    Exif,
}

/// Aturan pencocokan regex sederhana untuk memetakan nama berkas ke template tujuan (T3.10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegexRule {
    /// Pengenal aturan yang dicatat sebagai `rule_id` pada `MovePlan`.
    pub id: String,
    /// Pola regex yang dicocokkan ke nama berkas (`file_name`).
    pub pattern: String,
    /// Template tujuan jika pola cocok; mendukung capture `$1`, `$2` dan placeholder `{year}`, `{name}`, dll.
    pub target_template: String,
}

impl RegexRule {
    /// Membuat aturan regex baru dan memvalidasi sintaks regex-nya.
    pub fn new(
        id: impl Into<String>,
        pattern: impl Into<String>,
        target_template: impl Into<String>,
    ) -> Result<Self> {
        let pat = pattern.into();
        Regex::new(&pat).map_err(|err| {
            SfoError::InvalidConfig(format!("pola regex tidak valid '{pat}': {err}"))
        })?;
        Ok(Self {
            id: id.into(),
            pattern: pat,
            target_template: target_template.into(),
        })
    }
}

/// Format sub-folder tanggal (T3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DateFormat {
    /// Format `YYYY/MM`.
    #[default]
    YearMonth,
    /// Format `YYYY/MM/DD`.
    YearMonthDay,
}

/// Tanggal kalender (UTC) hasil ekstraksi dari `SystemTime`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl CalendarDate {
    /// Mengonversi `SystemTime` ke tanggal kalender UTC tanpa dependensi eksternal.
    ///
    /// Menggunakan algoritma `civil_from_days` (Howard Hinnant).
    pub fn from_system_time(time: SystemTime) -> Self {
        const SECS_PER_DAY: i64 = 86_400;

        let secs: i64 = match time.duration_since(UNIX_EPOCH) {
            Ok(dur) => i64::try_from(dur.as_secs()).unwrap_or(i64::MAX),
            Err(err) => {
                let s = i64::try_from(err.duration().as_secs()).unwrap_or(i64::MAX);
                s.saturating_neg()
            }
        };

        let days = secs.div_euclid(SECS_PER_DAY);
        civil_from_days(days)
    }

    pub fn year_string(self) -> String {
        format!("{:04}", self.year)
    }

    pub fn month_string(self) -> String {
        format!("{:02}", self.month)
    }

    pub fn day_string(self) -> String {
        format!("{:02}", self.day)
    }
}

fn civil_from_days(days_since_epoch: i64) -> CalendarDate {
    let z = days_since_epoch.saturating_add(719_468);
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365; // [0, 399]
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = if m <= 2 { y + 1 } else { y };

    CalendarDate {
        year: i32::try_from(year).unwrap_or(1970),
        month: m as u8,
        day: d as u8,
    }
}

/// Konfigurasi aturan organizer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrganizerRules {
    /// Kelompokkan berdasarkan kategori jenis berkas (default: `true`).
    pub by_category: bool,
    /// Kelompokkan berdasarkan tanggal (default: `true`).
    pub by_date: bool,
    /// Sumber tanggal untuk aturan tanggal (default: `DateSource::Modified`).
    pub date_source: DateSource,
    /// Format tanggal `YYYY/MM` atau `YYYY/MM/DD` (default: `DateFormat::YearMonth`).
    pub date_format: DateFormat,
    /// Template path kustom, mis. `{year}/{ext}/{name}`.
    /// Jika disetel, menggantikan kombinasi otomatis `by_category` + `by_date`.
    pub custom_template: Option<String>,
    /// Pemetaan ekstensi ke kategori yang dapat dikustomisasi.
    pub categories: CategoryMap,
    /// Aturan regex berurutan (aturan pertama yang cocok menang) (T3.10).
    #[serde(default)]
    pub regex_rules: Vec<RegexRule>,
}

impl Default for OrganizerRules {
    fn default() -> Self {
        Self {
            by_category: true,
            by_date: true,
            date_source: DateSource::Modified,
            date_format: DateFormat::YearMonth,
            custom_template: None,
            categories: CategoryMap::default(),
            regex_rules: Vec::new(),
        }
    }
}

impl OrganizerRules {
    /// Mengaktifkan atau menonaktifkan pengelompokan kategori.
    pub fn with_by_category(mut self, enabled: bool) -> Self {
        self.by_category = enabled;
        self
    }

    /// Mengaktifkan atau menonaktifkan pengelompokan tanggal.
    pub fn with_by_date(mut self, enabled: bool) -> Self {
        self.by_date = enabled;
        self
    }

    /// Mengatur sumber tanggal.
    pub fn with_date_source(mut self, source: DateSource) -> Self {
        self.date_source = source;
        self
    }

    /// Mengatur format tanggal (`YYYY/MM` atau `YYYY/MM/DD`).
    pub fn with_date_format(mut self, format: DateFormat) -> Self {
        self.date_format = format;
        self
    }

    /// Menetapkan template kustom seperti `{year}/{ext}/{name}`.
    pub fn with_custom_template(mut self, template: impl Into<String>) -> Self {
        self.custom_template = Some(template.into());
        self
    }

    /// Mengatur pemetaan kategori kustom.
    pub fn with_categories(mut self, categories: CategoryMap) -> Self {
        self.categories = categories;
        self
    }

    /// Menetapkan daftar aturan regex (T3.10).
    pub fn with_regex_rules(mut self, regex_rules: Vec<RegexRule>) -> Self {
        self.regex_rules = regex_rules;
        self
    }

    /// Mengekstrak tanggal efektif dari `FileEntry` sesuai `date_source`.
    pub fn extract_date(&self, entry: &FileEntry) -> CalendarDate {
        match self.date_source {
            DateSource::Modified => CalendarDate::from_system_time(entry.modified),
            DateSource::Created => {
                CalendarDate::from_system_time(entry.created.unwrap_or(entry.modified))
            }
            DateSource::Exif => {
                if self.categories.classify(&entry.path) == FileKind::Gambar {
                    if let Some(exif_date) = extract_exif_date(&entry.path) {
                        return exif_date;
                    }
                }
                CalendarDate::from_system_time(entry.modified)
            }
        }
    }

    /// Menghasilkan string template efektif berdasarkan aturan yang aktif.
    pub fn effective_template(&self) -> String {
        if let Some(custom) = &self.custom_template {
            return custom.clone();
        }

        let mut segments = Vec::new();
        if self.by_category {
            segments.push("{category}");
        }
        if self.by_date {
            match self.date_format {
                DateFormat::YearMonth => {
                    segments.push("{year}");
                    segments.push("{month}");
                }
                DateFormat::YearMonthDay => {
                    segments.push("{year}");
                    segments.push("{month}");
                    segments.push("{day}");
                }
            }
        }
        segments.push("{name}");
        segments.join("/")
    }

    /// Menghasilkan ID aturan yang deskriptif untuk dicatat di `MovePlan`.
    pub fn rule_id(&self) -> String {
        if self.custom_template.is_some() {
            return "custom_template".to_owned();
        }
        match (self.by_category, self.by_date, self.date_format) {
            (true, true, DateFormat::YearMonth) => "category+date_ym".to_owned(),
            (true, true, DateFormat::YearMonthDay) => "category+date_ymd".to_owned(),
            (true, false, _) => "category_only".to_owned(),
            (false, true, DateFormat::YearMonth) => "date_ym_only".to_owned(),
            (false, true, DateFormat::YearMonthDay) => "date_ymd_only".to_owned(),
            (false, false, _) => "flat".to_owned(),
        }
    }
}

/// Membaca tanggal pengambilan foto dari tag EXIF (`DateTimeOriginal`, `DateTimeDigitized`,
/// atau `DateTime`) pada gambar (T3.9).
pub fn extract_exif_date(path: &Path) -> Option<CalendarDate> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let exif_data = exif::Reader::new().read_from_container(&mut reader).ok()?;

    for tag in [Tag::DateTimeOriginal, Tag::DateTimeDigitized, Tag::DateTime] {
        if let Some(field) = exif_data.get_field(tag, In::PRIMARY) {
            if let Value::Ascii(ref vec_bytes) = field.value {
                if let Some(raw) = vec_bytes.first() {
                    if let Ok(dt) = exif::DateTime::from_ascii(raw) {
                        return Some(CalendarDate {
                            year: i32::from(dt.year),
                            month: dt.month,
                            day: dt.day,
                        });
                    }
                }
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn converts_known_unix_timestamps_to_calendar_dates() {
        // 1970-01-01
        let epoch = CalendarDate::from_system_time(UNIX_EPOCH);
        assert_eq!(
            epoch,
            CalendarDate {
                year: 1970,
                month: 1,
                day: 1
            }
        );

        // 2024-02-29 (tahun kabisat) = 19782 hari * 86400
        let leap =
            CalendarDate::from_system_time(UNIX_EPOCH + Duration::from_secs(19_782 * 86_400));
        assert_eq!(
            leap,
            CalendarDate {
                year: 2024,
                month: 2,
                day: 29
            }
        );

        // 2026-12-18 = 20805 hari * 86400
        let dec2026 =
            CalendarDate::from_system_time(UNIX_EPOCH + Duration::from_secs(20_805 * 86_400));
        assert_eq!(
            dec2026,
            CalendarDate {
                year: 2026,
                month: 12,
                day: 18
            }
        );
    }

    #[test]
    fn builds_expected_default_and_ymd_templates() {
        let rules = OrganizerRules::default();
        assert_eq!(
            rules.effective_template(),
            "{category}/{year}/{month}/{name}"
        );

        let ymd = OrganizerRules::default().with_date_format(DateFormat::YearMonthDay);
        assert_eq!(
            ymd.effective_template(),
            "{category}/{year}/{month}/{day}/{name}"
        );
    }
}
