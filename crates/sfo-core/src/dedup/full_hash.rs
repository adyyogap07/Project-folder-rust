//! Tahap 4 dedup: hash penuh BLAKE3 secara streaming dan thread pool `rayon` terbatas (T2.4).

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use rayon::{ThreadPool, ThreadPoolBuilder};

use crate::error::{Result, SfoError};

/// Ukuran buffer baca streaming (64 KB) agar penggunaan memori tetap rendah.
const STREAM_BUFFER_SIZE: usize = 64 * 1024;

/// Menghitung hash penuh BLAKE3 sebuah berkas secara streaming.
pub fn compute_full_hash(path: &Path) -> io::Result<[u8; 32]> {
    let mut file = File::open(path)?;
    compute_full_hash_from_reader(&mut file)
}

/// Menghitung hash penuh BLAKE3 dari reader apa pun.
pub fn compute_full_hash_from_reader<R: Read>(reader: &mut R) -> io::Result<[u8; 32]> {
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; STREAM_BUFFER_SIZE];

    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }

    Ok(*hasher.finalize().as_bytes())
}

/// Menentukan jumlah thread hashing default: jumlah core CPU dikurangi satu (minimal 1).
pub fn default_hash_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get().saturating_sub(1).max(1))
        .unwrap_or(1)
}

/// Membangun `rayon::ThreadPool` terbatas untuk hashing paralel.
pub fn build_hash_pool(threads: Option<usize>) -> Result<ThreadPool> {
    let num_threads = threads.unwrap_or_else(default_hash_threads).max(1);
    ThreadPoolBuilder::new()
        .num_threads(num_threads)
        .thread_name(|idx| format!("sfo-hash-{idx}"))
        .build()
        .map_err(|err| SfoError::ThreadPool(err.to_string()))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn full_hash_detects_single_byte_middle_difference() {
        let base = vec![0x55u8; 100_000];
        let mut diff = base.clone();
        diff[50_000] = 0x56;

        let h1 = compute_full_hash_from_reader(&mut Cursor::new(&base)).unwrap();
        let h2 = compute_full_hash_from_reader(&mut Cursor::new(&diff)).unwrap();
        assert_ne!(h1, h2);
    }

    #[test]
    fn default_hash_threads_is_at_least_one() {
        assert!(default_hash_threads() >= 1);
    }
}
