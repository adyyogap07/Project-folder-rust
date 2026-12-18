//! Blacklist folder sistem per OS dan normalisasi path (T4.1, T4.2).
//!
//! Blacklist sistem bersifat tetap dan tidak dapat dihapus oleh pengguna.
//! Penambahan folder pengecualian tambahan memerlukan konfirmasi khusus dan dicatat.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::error::{Result, SfoError};
use crate::logging::RedactedPath;

/// Daftar folder yang dilarang untuk disentuh oleh operasi destruktif.
#[derive(Debug, Clone)]
pub struct SystemBlacklist {
    /// Daftar default bawaan OS — privat sehingga tidak dapat diubah atau dihapus pengguna.
    system_paths: Vec<PathBuf>,
    /// Daftar pengecualian tambahan yang dikonfirmasi secara eksplisit oleh pengguna.
    extra_exclusions: Vec<PathBuf>,
}

impl Default for SystemBlacklist {
    fn default() -> Self {
        Self::for_current_os()
    }
}

impl SystemBlacklist {
    /// Membangun blacklist default sesuai sistem operasi saat ini (DESAIN.md bagian 9.2).
    pub fn for_current_os() -> Self {
        let mut system_paths = Vec::new();

        #[cfg(windows)]
        {
            system_paths.push(PathBuf::from(r"C:\Windows"));
            system_paths.push(PathBuf::from(r"C:\Program Files"));
            system_paths.push(PathBuf::from(r"C:\Program Files (x86)"));
            system_paths.push(PathBuf::from(r"C:\ProgramData"));

            if let Ok(sys_root) = std::env::var("SystemRoot") {
                let p = PathBuf::from(sys_root);
                if !system_paths
                    .iter()
                    .any(|existing| paths_equal(existing, &p))
                {
                    system_paths.push(p);
                }
            }
        }

        #[cfg(target_os = "macos")]
        {
            system_paths.push(PathBuf::from("/System"));
            system_paths.push(PathBuf::from("/Library"));
            system_paths.push(PathBuf::from("/usr"));
            system_paths.push(PathBuf::from("/bin"));
            system_paths.push(PathBuf::from("/sbin"));
            system_paths.push(PathBuf::from("/private"));
        }

        #[cfg(all(unix, not(target_os = "macos")))]
        {
            system_paths.push(PathBuf::from("/usr"));
            system_paths.push(PathBuf::from("/bin"));
            system_paths.push(PathBuf::from("/sbin"));
            system_paths.push(PathBuf::from("/lib"));
            system_paths.push(PathBuf::from("/etc"));
            system_paths.push(PathBuf::from("/boot"));
            system_paths.push(PathBuf::from("/proc"));
            system_paths.push(PathBuf::from("/sys"));
            system_paths.push(PathBuf::from("/dev"));
            system_paths.push(PathBuf::from("/var"));
        }

        Self {
            system_paths,
            extra_exclusions: Vec::new(),
        }
    }

    /// Mengembalikan daftar read-only folder sistem bawaan (untuk ditampilkan di Pengaturan UI).
    pub fn system_paths(&self) -> &[PathBuf] {
        &self.system_paths
    }

    /// Mengembalikan daftar pengecualian tambahan dari pengguna.
    pub fn extra_exclusions(&self) -> &[PathBuf] {
        &self.extra_exclusions
    }

    /// Menambahkan folder pengecualian tambahan setelah pengguna memberi konfirmasi eksplisit.
    ///
    /// Daftar sistem bawaan tidak pernah dapat dihapus.
    pub fn add_extra_exclusion(&mut self, path: &Path, confirmed: bool) -> Result<()> {
        if !confirmed {
            return Err(SfoError::SafetyViolation(
                "penambahan folder pengecualian memerlukan konfirmasi khusus".to_owned(),
            ));
        }
        let normalized = normalize_path(path)?;
        tracing::info!(
            path = %RedactedPath(&normalized),
            "menambahkan folder pengecualian tambahan ke blacklist"
        );
        if !self
            .extra_exclusions
            .iter()
            .any(|existing| paths_equal(existing, &normalized))
        {
            self.extra_exclusions.push(normalized);
        }
        Ok(())
    }

    /// Memeriksa apakah `path` (setelah `canonicalize` / normalisasi) berada di dalam blacklist.
    pub fn is_blacklisted(&self, path: &Path) -> Result<bool> {
        let normalized = normalize_path(path)?;
        Ok(self.matches_normalized(&normalized) || self.matches_raw_if_system(path))
    }

    /// Memeriksa apakah `normalized` berada di dalam blacklist, dan menolak jika ya.
    pub fn ensure_allowed(&self, path: &Path) -> Result<PathBuf> {
        let normalized = normalize_path(path)?;
        if self.matches_normalized(&normalized) || self.matches_raw_if_system(path) {
            return Err(SfoError::SafetyViolation(format!(
                "path '{}' berada di dalam folder sistem yang dilindungi",
                RedactedPath(path)
            )));
        }
        Ok(normalized)
    }

    fn matches_normalized(&self, candidate: &Path) -> bool {
        if self.is_macos_temp_exception(candidate) {
            return false;
        }
        self.system_paths
            .iter()
            .chain(self.extra_exclusions.iter())
            .any(|blocked| is_same_or_descendant(candidate, blocked))
    }

    fn matches_raw_if_system(&self, raw: &Path) -> bool {
        if self.is_macos_temp_exception(raw) {
            return false;
        }
        self.system_paths
            .iter()
            .any(|blocked| is_same_or_descendant(raw, blocked))
    }

    /// Di macOS, `/tmp` dan `/var/folders` adalah symlink ke `/private/tmp` dan
    /// `/private/var/folders`. Direktori temporer tersebut diizinkan agar tidak
    /// memblokir operasi sementara pengguna maupun pengujian, sementara `/private`,
    /// `/private/etc`, `/private/var/db`, `/private/var/root`, dll. tetap diblokir.
    fn is_macos_temp_exception(&self, path: &Path) -> bool {
        #[cfg(target_os = "macos")]
        {
            let clean = strip_windows_verbatim(path);
            clean.starts_with(Path::new("/private/tmp"))
                || clean.starts_with(Path::new("/private/var/folders"))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = path;
            false
        }
    }
}

/// Menormalisasi path (`fs::canonicalize`) meskipun bagian ujungnya belum ada di disk (T4.2).
///
/// Jika `path` belum ada (misalnya path tujuan `MovePlan`), fungsi mencari leluhur
/// terdalam yang ada, melakukan `canonicalize` pada leluhur tersebut, lalu
/// menempelkan komponen sisanya sambil menolak `..` yang melewati root.
pub fn normalize_path(path: &Path) -> Result<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err(SfoError::InvalidConfig(
            "path tidak boleh kosong".to_owned(),
        ));
    }

    if let Ok(canon) = fs::canonicalize(path) {
        return Ok(canon);
    }

    // Kumpulkan komponen tail sambil mundur ke leluhur yang ada di disk.
    let abs_candidate = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };

    let mut existing = abs_candidate.as_path();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();

    while !existing.exists() {
        match existing.file_name() {
            Some(name) => {
                tail.push(name.to_os_string());
                match existing.parent() {
                    Some(parent) => existing = parent,
                    None => break,
                }
            }
            None => break,
        }
    }

    let base = if existing.exists() {
        fs::canonicalize(existing)?
    } else {
        lexical_clean(&abs_candidate)?
    };

    let mut result = base;
    for seg in tail.into_iter().rev() {
        if seg == "." {
            continue;
        }
        if seg == ".." {
            if !result.pop() {
                return Err(SfoError::SafetyViolation(
                    "upaya path traversal keluar dari root ditolak".to_owned(),
                ));
            }
            continue;
        }
        result.push(seg);
    }

    Ok(result)
}

fn lexical_clean(path: &Path) -> Result<PathBuf> {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return Err(SfoError::SafetyViolation(
                        "upaya path traversal keluar dari root ditolak".to_owned(),
                    ));
                }
            }
            Component::Normal(seg) => out.push(seg),
        }
    }
    Ok(out)
}

/// Memeriksa apakah `candidate` sama dengan atau berada di dalam `base` (peka OS case-sensitivity).
pub fn is_same_or_descendant(candidate: &Path, base: &Path) -> bool {
    let c_clean = strip_windows_verbatim(candidate);
    let b_clean = strip_windows_verbatim(base);

    let c_comps: Vec<String> = c_clean
        .components()
        .map(|c| normalize_component(&c))
        .collect();
    let b_comps: Vec<String> = b_clean
        .components()
        .map(|c| normalize_component(&c))
        .collect();

    if b_comps.is_empty() || c_comps.len() < b_comps.len() {
        return false;
    }

    c_comps[..b_comps.len()] == b_comps[..]
}

fn paths_equal(a: &Path, b: &Path) -> bool {
    is_same_or_descendant(a, b) && is_same_or_descendant(b, a)
}

fn strip_windows_verbatim(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let raw = path.to_string_lossy();
        if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = raw.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

fn normalize_component(comp: &Component<'_>) -> String {
    let raw = comp.as_os_str().to_string_lossy();
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        raw.to_ascii_lowercase()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        raw.into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_blacklist_is_non_empty_and_blocks_os_dirs() {
        let bl = SystemBlacklist::default();
        assert!(!bl.system_paths().is_empty());

        #[cfg(windows)]
        {
            assert!(bl
                .is_blacklisted(Path::new(r"c:\windows\System32\cmd.exe"))
                .unwrap());
            assert!(bl
                .is_blacklisted(Path::new(r"C:\Program Files\App"))
                .unwrap());
        }

        #[cfg(all(unix, not(target_os = "macos")))]
        {
            assert!(bl.is_blacklisted(Path::new("/etc/passwd")).unwrap());
            assert!(bl.is_blacklisted(Path::new("/usr/bin")).unwrap());
        }

        #[cfg(target_os = "macos")]
        {
            assert!(bl.is_blacklisted(Path::new("/System/Library")).unwrap());
            assert!(bl.is_blacklisted(Path::new("/private/etc")).unwrap());
        }
    }

    #[test]
    fn extra_exclusion_requires_confirmation() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut bl = SystemBlacklist::default();

        assert!(bl.add_extra_exclusion(dir.path(), false).is_err());
        assert!(bl.add_extra_exclusion(dir.path(), true).is_ok());
        assert!(bl.is_blacklisted(&dir.path().join("sub/file.txt")).unwrap());
    }
}
