//! Tahap 3 dedup: hash parsial BLAKE3 (4 KB awal dan 4 KB akhir) (T2.3).

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// Ukuran jendela baca di awal dan akhir berkas (4 KB).
pub const PARTIAL_HASH_WINDOW: usize = 4_096;

/// Menghitung hash parsial BLAKE3 dari berkas di disk (4 KB awal + 4 KB akhir).
pub fn compute_partial_hash(path: &Path, size: u64) -> io::Result<[u8; 32]> {
    let mut file = File::open(path)?;
    compute_partial_hash_from_reader(&mut file, size)
}

/// Menghitung hash parsial BLAKE3 dari reader yang mendukung `Read + Seek`.
///
/// - Jika `size <= 2 * PARTIAL_HASH_WINDOW` (8 KB), seluruh berkas dibaca sekali.
/// - Jika `size > 8 KB`, membaca 4 KB awal lalu melompat ke `size - 4096` dan membaca 4 KB akhir.
pub fn compute_partial_hash_from_reader<R: Read + Seek>(
    reader: &mut R,
    size: u64,
) -> io::Result<[u8; 32]> {
    let mut hasher = blake3::Hasher::new();
    let double_window = (PARTIAL_HASH_WINDOW as u64) * 2;

    if size <= double_window {
        let mut buf = [0u8; PARTIAL_HASH_WINDOW * 2];
        let mut remaining = size as usize;
        let mut offset = 0usize;
        while remaining > 0 {
            let n = reader.read(&mut buf[offset..offset + remaining])?;
            if n == 0 {
                break;
            }
            offset += n;
            remaining -= n;
        }
        hasher.update(&buf[..offset]);
    } else {
        let mut head = [0u8; PARTIAL_HASH_WINDOW];
        reader.read_exact(&mut head)?;
        hasher.update(&head);

        let tail_offset = size - (PARTIAL_HASH_WINDOW as u64);
        reader.seek(SeekFrom::Start(tail_offset))?;
        let mut tail = [0u8; PARTIAL_HASH_WINDOW];
        reader.read_exact(&mut tail)?;
        hasher.update(&tail);
    }

    Ok(*hasher.finalize().as_bytes())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn partial_hash_detects_head_and_tail_differences() {
        let base = vec![0x42u8; 20_000];
        let mut head_diff = base.clone();
        head_diff[10] = 0x99;
        let mut tail_diff = base.clone();
        tail_diff[19_990] = 0x99;

        let h_base =
            compute_partial_hash_from_reader(&mut Cursor::new(&base), base.len() as u64).unwrap();
        let h_head =
            compute_partial_hash_from_reader(&mut Cursor::new(&head_diff), head_diff.len() as u64)
                .unwrap();
        let h_tail =
            compute_partial_hash_from_reader(&mut Cursor::new(&tail_diff), tail_diff.len() as u64)
                .unwrap();

        assert_ne!(h_base, h_head);
        assert_ne!(h_base, h_tail);
    }
}
