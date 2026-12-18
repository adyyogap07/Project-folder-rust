//! Renderer dan sanitizer template path (T3.3, T3.4, T3.8).
//!
//! Mendukung placeholder `{year}`, `{month}`, `{day}`, `{ext}`, `{name}`, `{category}`.
//! Menghapus `..`, separator ganda, karakter terlarang OS, dan membatasi setiap
//! komponen path maksimal 255 byte UTF-8.

use std::path::PathBuf;

/// Batas panjang maksimum per komponen path (byte) sesuai batas umum OS (T3.8).
pub const MAX_COMPONENT_BYTES: usize = 255;

/// Nilai placeholder yang disuntikkan ke dalam template path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateContext {
    pub year: String,
    pub month: String,
    pub day: String,
    pub ext: String,
    pub name: String,
    pub category: String,
}

/// Merender template path relatif yang aman dan tersanitasi.
///
/// Mengembalikan `None` jika hasil sanitasi tidak menghasilkan komponen apa pun.
pub fn render_template(template: &str, ctx: &TemplateContext) -> Option<PathBuf> {
    let replaced = template
        .replace("{year}", &ctx.year)
        .replace("{month}", &ctx.month)
        .replace("{day}", &ctx.day)
        .replace("{ext}", &ctx.ext)
        .replace("{name}", &ctx.name)
        .replace("{category}", &ctx.category);

    // Normalisasi backslash ke slash lalu pecah per segmen (otomatis menghapus separator ganda).
    let normalized = replaced.replace('\\', "/");
    let raw_segments: Vec<&str> = normalized.split('/').filter(|s| !s.is_empty()).collect();

    let mut clean_segments: Vec<String> = Vec::new();
    for raw in raw_segments {
        // Sanitasi karakter terlarang terlebih dahulu agar kombinasi seperti `.>.` tidak membentuk `..` belakangan.
        let mut sanitized = sanitize_component(raw);
        while sanitized.contains("..") {
            sanitized = sanitized.replace("..", "");
        }
        let sanitized = sanitize_component(&sanitized);
        if sanitized.is_empty() || sanitized == "." {
            continue;
        }
        clean_segments.push(sanitized);
    }

    if clean_segments.is_empty() {
        return None;
    }

    let last_idx = clean_segments.len() - 1;
    let mut path = PathBuf::new();
    for (idx, seg) in clean_segments.into_iter().enumerate() {
        let bounded = if idx == last_idx {
            truncate_filename_bytes(&seg, MAX_COMPONENT_BYTES)
        } else {
            truncate_utf8_bytes(&seg, MAX_COMPONENT_BYTES)
        };
        if !bounded.is_empty() {
            path.push(bounded);
        }
    }

    if path.as_os_str().is_empty() {
        None
    } else {
        Some(path)
    }
}

/// Membersihkan satu komponen nama berkas/folder dari karakter terlarang OS.
pub fn sanitize_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if is_forbidden_char(ch) {
            continue;
        }
        out.push(ch);
    }

    // Windows tidak mengizinkan spasi atau titik di akhir nama komponen.
    let trimmed = out.trim().trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        return String::new();
    }

    if is_windows_reserved_name(trimmed) {
        format!("_{trimmed}")
    } else {
        trimmed.to_owned()
    }
}

fn is_forbidden_char(ch: char) -> bool {
    ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
}

fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Memotong string UTF-8 agar panjang byte tidak melebihi `max_bytes` tanpa membelah karakter.
pub fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].trim_end_matches(['.', ' ']).to_owned()
}

/// Memotong nama berkas ke `max_bytes` sambil mempertahankan ekstensi jika memungkinkan.
pub fn truncate_filename_bytes(filename: &str, max_bytes: usize) -> String {
    if filename.len() <= max_bytes {
        return filename.to_owned();
    }

    if let Some(dot_idx) = filename.rfind('.') {
        let stem = &filename[..dot_idx];
        let ext_with_dot = &filename[dot_idx..];
        if !stem.is_empty() && ext_with_dot.len() < max_bytes {
            let max_stem_bytes = max_bytes - ext_with_dot.len();
            let truncated_stem = truncate_utf8_bytes(stem, max_stem_bytes);
            if !truncated_stem.is_empty() {
                return format!("{truncated_stem}{ext_with_dot}");
            }
        }
    }

    truncate_utf8_bytes(filename, max_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_ctx() -> TemplateContext {
        TemplateContext {
            year: "2026".to_owned(),
            month: "12".to_owned(),
            day: "18".to_owned(),
            ext: "pdf".to_owned(),
            name: "laporan.pdf".to_owned(),
            category: "Dokumen".to_owned(),
        }
    }

    #[test]
    fn renders_all_placeholders_cleanly() {
        let rendered = render_template(
            "{category}/{year}/{month}/{day}/{ext}/{name}",
            &sample_ctx(),
        )
        .unwrap();
        assert_eq!(
            rendered,
            PathBuf::from("Dokumen/2026/12/18/pdf/laporan.pdf")
        );
    }

    #[test]
    fn sanitizes_traversal_duplicate_separators_and_forbidden_chars() {
        let rendered = render_template(
            "../../{category}//\\\\{year}:*?<>{month}/{name}",
            &sample_ctx(),
        )
        .unwrap();
        assert_eq!(rendered, PathBuf::from("Dokumen/202612/laporan.pdf"));
    }

    #[test]
    fn truncates_long_filename_to_255_bytes_preserving_extension() {
        let mut ctx = sample_ctx();
        ctx.name = format!("{}.pdf", "a".repeat(300));
        let rendered = render_template("{category}/{name}", &ctx).unwrap();
        let file_name = rendered.file_name().unwrap().to_str().unwrap();
        assert!(file_name.len() <= MAX_COMPONENT_BYTES);
        assert!(file_name.ends_with(".pdf"));
    }

    #[test]
    fn prefixes_windows_reserved_device_names() {
        let mut ctx = sample_ctx();
        ctx.name = "CON.txt".to_owned();
        let rendered = render_template("{name}", &ctx).unwrap();
        assert_eq!(rendered, PathBuf::from("_CON.txt"));
    }

    #[test]
    fn strips_dotdot_formed_after_forbidden_char_removal() {
        let mut ctx = sample_ctx();
        ctx.name = String::new();
        ctx.category = String::new();
        ctx.ext = String::new();
        let rendered = render_template(".>.0", &ctx).unwrap();
        assert_eq!(rendered, PathBuf::from("0"));
    }
}
