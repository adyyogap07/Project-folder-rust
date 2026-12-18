//! Generator dataset uji resmi untuk Smart File Organizer & Duplicate Finder (T0.8, T7.1).
//!
//! Mencakup seluruh kasus uji di DESAIN.md bagian 12.1:
//! - Berkas identik (termasuk variasi nama salinan)
//! - Berkas hampir identik (sama pada 4 KB awal & 4 KB akhir, beda di tengah)
//! - Berkas berbeda satu byte (awal, tengah, akhir)
//! - Hardlink dan symlink (termasuk symlink loop)
//! - Nama Unicode dan non-UTF-8 (Unix)
//! - Path panjang (> 260 karakter)
//! - Gambar JPEG dengan EXIF dan tanpa EXIF

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Ringkasan artefak dataset uji yang berhasil dibuat di disk.
#[derive(Debug, Clone)]
pub struct GeneratedDataset {
    pub root: PathBuf,
    pub identical_group: Vec<PathBuf>,
    pub near_identical_pair: (PathBuf, PathBuf),
    pub one_byte_diff_files: Vec<PathBuf>,
    pub hardlink_pair: (PathBuf, PathBuf),
    pub symlink_created: bool,
    pub symlink_loop_created: bool,
    pub unicode_file: PathBuf,
    pub non_utf8_file: Option<PathBuf>,
    pub long_path_file: PathBuf,
    pub jpeg_with_exif: PathBuf,
    pub jpeg_without_exif: PathBuf,
}

/// Membuat dataset uji lengkap di bawah folder `root`.
pub fn generate_dataset(root: &Path) -> std::io::Result<GeneratedDataset> {
    fs::create_dir_all(root)?;

    // 1. File identik (24 KB agar melewati jendela hash parsial 8 KB).
    let identical_payload = deterministic_bytes(24 * 1024, 0x3A);
    let id_1 = root.join("documents/laporan.bin");
    let id_2 = root.join("downloads/laporan (1).bin");
    let id_3 = root.join("desktop/laporan - copy.bin");
    write_bytes(&id_1, &identical_payload)?;
    write_bytes(&id_2, &identical_payload)?;
    write_bytes(&id_3, &identical_payload)?;

    // 2. File hampir identik (4 KB awal dan 4 KB akhir identik, bagian tengah berbeda).
    let near_base = deterministic_bytes(24 * 1024, 0x5B);
    let near_a = root.join("near/sample_a.bin");
    let near_b = root.join("near/sample_b.bin");
    let mut near_payload_b = near_base.clone();
    near_payload_b[12 * 1024] ^= 0xFF;
    write_bytes(&near_a, &near_base)?;
    write_bytes(&near_b, &near_payload_b)?;

    // 3. Berbeda satu byte (awal, tengah, akhir).
    let base_16k = deterministic_bytes(16 * 1024, 0x71);
    let mut diff_head = base_16k.clone();
    diff_head[0] ^= 0x01;
    let mut diff_mid = base_16k.clone();
    diff_mid[8 * 1024] ^= 0x01;
    let mut diff_tail = base_16k.clone();
    diff_tail[16 * 1024 - 1] ^= 0x01;

    let p_base = root.join("one_byte/base.dat");
    let p_head = root.join("one_byte/diff_head.dat");
    let p_mid = root.join("one_byte/diff_mid.dat");
    let p_tail = root.join("one_byte/diff_tail.dat");
    write_bytes(&p_base, &base_16k)?;
    write_bytes(&p_head, &diff_head)?;
    write_bytes(&p_mid, &diff_mid)?;
    write_bytes(&p_tail, &diff_tail)?;

    // 4. Hardlink.
    let hl_orig = root.join("hardlinks/original.bin");
    let hl_link = root.join("hardlinks/linked.bin");
    write_bytes(&hl_orig, &deterministic_bytes(10 * 1024, 0x9E))?;
    if !hl_link.exists() {
        fs::hard_link(&hl_orig, &hl_link)?;
    }

    // 5. Symlink & symlink loop.
    let (symlink_created, symlink_loop_created) = create_symlinks(root, &id_1)?;

    // 6. Nama Unicode.
    let unicode_file = root.join("unicode/catatan_日本語_é_café.txt");
    write_bytes(&unicode_file, b"konten unicode")?;

    // 7. Nama non-UTF-8 (Unix).
    let non_utf8_file = create_non_utf8_file(root)?;

    // 8. Path panjang (> 260 karakter).
    let long_path_file = create_long_path_file(root)?;

    // 9. Gambar JPEG dengan EXIF dan tanpa EXIF.
    let jpeg_with_exif = root.join("images/with_exif.jpg");
    let jpeg_without_exif = root.join("images/without_exif.jpg");
    write_bytes(&jpeg_with_exif, &minimal_jpeg_with_exif())?;
    write_bytes(&jpeg_without_exif, &minimal_jpeg_without_exif())?;

    Ok(GeneratedDataset {
        root: root.to_path_buf(),
        identical_group: vec![id_1, id_2, id_3],
        near_identical_pair: (near_a, near_b),
        one_byte_diff_files: vec![p_base, p_head, p_mid, p_tail],
        hardlink_pair: (hl_orig, hl_link),
        symlink_created,
        symlink_loop_created,
        unicode_file,
        non_utf8_file,
        long_path_file,
        jpeg_with_exif,
        jpeg_without_exif,
    })
}

fn write_bytes(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let os_path = windows_extended_if_long(path);
    if let Some(parent) = os_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut f = File::create(&os_path)?;
    f.write_all(data)
}

fn windows_extended_if_long(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        if s.len() >= 240 && !s.starts_with(r"\\?\") {
            return PathBuf::from(format!(r"\\?\{s}"));
        }
    }
    path.to_path_buf()
}

fn deterministic_bytes(len: usize, seed: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut x = seed;
    for i in 0..len {
        x = x
            .wrapping_mul(33)
            .wrapping_add((i & 0xFF) as u8)
            .wrapping_add(17);
        out.push(x);
    }
    out
}

fn create_symlinks(root: &Path, target_file: &Path) -> std::io::Result<(bool, bool)> {
    let sym_dir = root.join("symlinks");
    fs::create_dir_all(&sym_dir)?;
    let link_file = sym_dir.join("alias.bin");
    let loop_dir = sym_dir.join("loop_to_root");

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        if !link_file.exists() {
            symlink(target_file, &link_file)?;
        }
        if !loop_dir.exists() {
            symlink(root, &loop_dir)?;
        }
        Ok((true, true))
    }

    #[cfg(windows)]
    {
        use std::os::windows::fs::{symlink_dir, symlink_file};
        // Di Windows tanpa Developer Mode / hak admin, pembuatan symlink bisa gagal dengan EACCES/1314.
        let file_ok = if !link_file.exists() {
            symlink_file(target_file, &link_file).is_ok()
        } else {
            true
        };
        let dir_ok = if !loop_dir.exists() {
            symlink_dir(root, &loop_dir).is_ok()
        } else {
            true
        };
        Ok((file_ok, dir_ok))
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = (target_file, link_file, loop_dir);
        Ok((false, false))
    }
}

fn create_non_utf8_file(root: &Path) -> std::io::Result<Option<PathBuf>> {
    #[cfg(unix)]
    {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        let dir = root.join("non_utf8");
        fs::create_dir_all(&dir)?;
        let raw_name = OsString::from_vec(vec![
            b'f', b'i', b'l', b'e', b'_', 0xFF, 0xFE, b'.', b'b', b'i', b'n',
        ]);
        let path = dir.join(raw_name);
        write_bytes(&path, b"non-utf8 filename payload")?;
        Ok(Some(path))
    }

    #[cfg(not(unix))]
    {
        let _ = root;
        Ok(None)
    }
}

fn create_long_path_file(root: &Path) -> std::io::Result<PathBuf> {
    let mut dir = root.join("long_path");
    // Tambah segmen bersarang hingga panjang path total pasti > 280 karakter.
    for i in 0..6 {
        dir = dir.join(format!(
            "nested_segment_directory_name_{i}_padding_abcdefghij"
        ));
    }
    let file_path = dir.join("very_long_target_filename_exceeding_legacy_max_path_limit.txt");
    write_bytes(&file_path, b"long path payload")?;
    Ok(file_path)
}

/// Menghasilkan JPEG minimal valid tanpa segmen EXIF APP1.
pub fn minimal_jpeg_without_exif() -> Vec<u8> {
    vec![
        0xFF, 0xD8, // SOI
        0xFF, 0xE0, 0x00, 0x10, // APP0 JFIF (16 byte)
        b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0xFF,
        0xD9, // EOI
    ]
}

/// Menghasilkan JPEG minimal valid dengan segmen APP1 EXIF (`Exif\0\0` + header TIFF + DateTime).
pub fn minimal_jpeg_with_exif() -> Vec<u8> {
    // TIFF little-endian minimal berisi 1 tag IFD0: 0x0132 (DateTime) -> "2025:06:15 10:30:00\0" (20 byte)
    let mut exif_body = Vec::new();
    exif_body.extend_from_slice(b"Exif\0\0");
    // Header TIFF (8 byte): "II", 42, offset IFD0 = 8
    exif_body.extend_from_slice(&[b'I', b'I', 0x2A, 0x00, 0x08, 0x00, 0x00, 0x00]);
    // Jumlah entri IFD0 = 1 (2 byte)
    exif_body.extend_from_slice(&[0x01, 0x00]);
    // Entri tag 0x0132 (DateTime), tipe ASCII (2), count = 20, offset nilai = 8 + 2 + 12 + 4 = 26
    exif_body.extend_from_slice(&[
        0x32, 0x01, // Tag 0x0132
        0x02, 0x00, // Type ASCII
        0x14, 0x00, 0x00, 0x00, // Count 20
        0x1A, 0x00, 0x00, 0x00, // Offset 26
    ]);
    // Next IFD offset = 0 (4 byte)
    exif_body.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]);
    // Nilai string tanggal (20 byte)
    exif_body.extend_from_slice(b"2025:06:15 10:30:00\0");

    let segment_len = (exif_body.len() + 2) as u16;
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
    out.extend_from_slice(&segment_len.to_be_bytes());
    out.extend_from_slice(&exif_body);
    out.extend_from_slice(&[0xFF, 0xD9]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_complete_dataset_without_errors() {
        let dir = tempfile::TempDir::new().unwrap();
        let ds = generate_dataset(dir.path()).unwrap();
        assert_eq!(ds.identical_group.len(), 3);
        assert!(ds.long_path_file.to_string_lossy().len() > 260);
        assert!(fs::read(&ds.jpeg_with_exif)
            .unwrap()
            .windows(4)
            .any(|w| w == b"Exif"));
    }
}
