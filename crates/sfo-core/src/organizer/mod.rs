//! Modul Organizer (`organizer`) untuk menyusun rencana pemindahan berkas (Epik 3).
//!
//! Fitur MVP (T3.1–T3.8):
//! - Pemetaan ekstensi ke kategori yang dapat dikonfigurasi (`CategoryMap`)
//! - Aturan tanggal berbasis mtime/ctime (`YYYY/MM` atau `YYYY/MM/DD`)
//! - Template path dengan placeholder `{year}`, `{month}`, `{day}`, `{ext}`, `{name}`, `{category}`
//! - Sanitasi template (anti `..`, separator ganda, karakter terlarang OS, batas 255 byte/komponen)
//! - Pembuatan `MovePlan` dry-run lengkap dengan deteksi konflik `_1`, `_2`, dan `SkipReason`

pub mod category;
pub mod plan;
pub mod rules;
pub mod template;

pub use category::CategoryMap;
pub use plan::{build_plan, DryRunSummary, MovePlan, OrganizePlan, SkipReason};
pub use rules::{
    extract_exif_date, CalendarDate, DateFormat, DateSource, OrganizerRules, RegexRule,
};
pub use template::{render_template, sanitize_component, TemplateContext, MAX_COMPONENT_BYTES};
