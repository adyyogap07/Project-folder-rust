//! Modul deteksi duplikat bertingkat (`dedup`).
//!
//! Pipeline sesuai DESAIN.md bagian 6.1:
//! 1. Kelompokkan berdasarkan ukuran (+ opsional nama berkas), buang tunggal (T2.1, T2.6).
//! 2. Deteksi hardlink berdasarkan `FileId`, tandai dan tidak dihitung duplikat (T2.2).
//! 3. Hash parsial BLAKE3 (4 KB awal + 4 KB akhir), buang yang unik (T2.3).
//! 4. Hash penuh BLAKE3 secara paralel dengan `rayon` thread pool terbatas (T2.4).
//! 5. Validasi dan pemanfaatan `HashCache` SQLite (T2.7).
//! 6. Pemilihan master: folder prioritas → tertua → nama paling bersih (T2.5).

pub mod cache;
pub mod full_hash;
pub mod hardlink;
pub mod master;
pub mod partial_hash;
pub mod phash;
pub mod size_group;

use std::collections::HashMap;
use std::path::PathBuf;

use rayon::prelude::*;

use crate::error::Result;
use crate::logging::RedactedPath;
use crate::model::FileEntry;
use crate::scanner::{ControlState, ScanControl};

pub use cache::HashCache;
pub use full_hash::{build_hash_pool, compute_full_hash, default_hash_threads};
pub use hardlink::{partition_hardlinks, HardlinkPartition};
pub use master::{select_master, MasterPolicy};
pub use partial_hash::{
    compute_partial_hash, compute_partial_hash_from_reader, PARTIAL_HASH_WINDOW,
};
pub use phash::{
    compute_image_phash, compute_phash_from_image, find_similar_images, hamming_distance,
    SimilarImageGroup, DEFAULT_PHASH_MAX_DISTANCE,
};
pub use size_group::{group_by_size, MatchMode};

/// Grup berkas duplikat yang terverifikasi oleh hash penuh BLAKE3.
#[derive(Debug, Clone)]
pub struct DuplicateGroup {
    /// Hash penuh BLAKE3 32-byte.
    pub hash: [u8; 32],
    /// Ukuran setiap berkas dalam grup (byte).
    pub size: u64,
    /// Semua berkas dalam grup (termasuk hardlink bila ada).
    pub files: Vec<FileEntry>,
    /// Indeks berkas master di dalam `files`.
    pub master: usize,
    /// Indeks berkas di dalam `files` yang berbagi `FileId` (hardlink) sehingga
    /// tidak dihitung sebagai duplikat yang menghemat ruang.
    pub hardlinks: Vec<usize>,
}

impl DuplicateGroup {
    /// Menghitung ruang disk (byte) yang benar-benar dapat dibebaskan dari grup ini.
    ///
    /// Hardlink tidak dihitung karena tidak menghemat ruang fisik.
    pub fn reclaimable_bytes(&self) -> u64 {
        let distinct_copies = self.files.len().saturating_sub(self.hardlinks.len());
        let removable = distinct_copies.saturating_sub(1);
        self.size.saturating_mul(removable as u64)
    }
}

/// Catatan error non-fatal saat hashing berkas tertentu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DedupError {
    /// Path berkas yang gagal di-hash.
    pub path: PathBuf,
    /// Alasan kegagalan.
    pub reason: String,
}

/// Konfigurasi pencarian duplikat.
#[derive(Debug, Clone, Default)]
pub struct DedupConfig {
    /// Mode pencocokan: konten saja atau nama + konten.
    pub match_mode: MatchMode,
    /// Kebijakan pemilihan berkas master.
    pub master_policy: MasterPolicy,
    /// Jumlah thread hashing (`None` = jumlah core dikurangi 1, minimal 1).
    pub hash_threads: Option<usize>,
}

impl DedupConfig {
    /// Mengatur mode pencocokan.
    pub fn with_match_mode(mut self, mode: MatchMode) -> Self {
        self.match_mode = mode;
        self
    }

    /// Mengatur kebijakan pemilihan master.
    pub fn with_master_policy(mut self, policy: MasterPolicy) -> Self {
        self.master_policy = policy;
        self
    }

    /// Mengatur jumlah thread hashing secara eksplisit.
    pub fn with_hash_threads(mut self, threads: usize) -> Self {
        self.hash_threads = Some(threads.max(1));
        self
    }
}

/// Hasil lengkap pencarian duplikat.
#[derive(Debug, Clone)]
pub struct DedupResult {
    /// Daftar grup duplikat, diurutkan dari penghematan ruang terbesar.
    pub groups: Vec<DuplicateGroup>,
    /// Total ruang (byte) yang dapat dibebaskan di seluruh grup.
    pub total_reclaimable_bytes: u64,
    /// Error non-fatal (berkas hilang / permission denied saat hashing).
    pub errors: Vec<DedupError>,
    /// `true` jika proses dibatalkan melalui `ScanControl`.
    pub cancelled: bool,
}

/// Menjalankan pipeline deteksi duplikat bertingkat pada daftar `FileEntry`.
pub fn find_duplicates(
    entries: Vec<FileEntry>,
    config: &DedupConfig,
    cache: Option<&HashCache>,
    control: &ScanControl,
) -> Result<DedupResult> {
    let pool = build_hash_pool(config.hash_threads)?;
    let size_groups = group_by_size(entries, config.match_mode);

    let mut groups = Vec::new();
    let mut errors = Vec::new();
    let mut cancelled = false;

    for size_group in size_groups {
        if control.check() == ControlState::Cancelled {
            cancelled = true;
            break;
        }

        // Tahap 2: Pisahkan hardlink (T2.2). Jika hanya 1 FileId unik, bukan duplikat.
        let mut partition = partition_hardlinks(size_group);
        if partition.representatives.len() < 2 {
            continue;
        }

        // Tahap 3: Hash parsial (4 KB awal + 4 KB akhir) dengan cache & paralelisme (T2.3, T2.7).
        let (partial_buckets, partial_cancelled) = hash_stage(
            partition.representatives,
            HashStageKind::Partial,
            &pool,
            cache,
            control,
            &mut errors,
        )?;
        if partial_cancelled {
            cancelled = true;
            break;
        }

        // Tahap 4: Hash penuh BLAKE3 hanya untuk grup yang lolos hash parsial (T2.4, T2.7).
        for partial_candidates in partial_buckets.into_values() {
            if partial_candidates.len() < 2 {
                continue;
            }
            if control.check() == ControlState::Cancelled {
                cancelled = true;
                break;
            }

            let (full_buckets, full_cancelled) = hash_stage(
                partial_candidates,
                HashStageKind::Full,
                &pool,
                cache,
                control,
                &mut errors,
            )?;
            if full_cancelled {
                cancelled = true;
                break;
            }

            for (full_hash, mut dup_files) in full_buckets {
                if dup_files.len() < 2 {
                    continue;
                }

                let size = dup_files[0].size;

                // Pasang kembali hardlink yang dimiliki FileId dalam grup ini dan tandai indeksnya.
                let mut hardlink_indices = Vec::new();
                let mut attached_extras = Vec::new();
                for entry in &dup_files {
                    if let Some(extras) = partition.extras_by_id.remove(&entry.file_id) {
                        attached_extras.extend(extras);
                    }
                }
                for extra in attached_extras {
                    hardlink_indices.push(dup_files.len());
                    dup_files.push(extra);
                }

                // Tahap 5: Pilih berkas master (T2.5).
                let master = select_master(&dup_files, &hardlink_indices, &config.master_policy);

                groups.push(DuplicateGroup {
                    hash: full_hash,
                    size,
                    files: dup_files,
                    master,
                    hardlinks: hardlink_indices,
                });
            }
        }

        if cancelled {
            break;
        }
    }

    // Urutkan grup dari ruang yang dapat dibebaskan terbesar ke terkecil.
    groups.sort_by_key(|a| std::cmp::Reverse(a.reclaimable_bytes()));

    let total_reclaimable_bytes = groups
        .iter()
        .fold(0u64, |acc, g| acc.saturating_add(g.reclaimable_bytes()));

    tracing::info!(
        duplicate_groups = groups.len(),
        reclaimable_bytes = total_reclaimable_bytes,
        errors = errors.len(),
        cancelled = cancelled,
        "pencarian duplikat selesai"
    );

    Ok(DedupResult {
        groups,
        total_reclaimable_bytes,
        errors,
        cancelled,
    })
}

#[derive(Debug, Clone, Copy)]
enum HashStageKind {
    Partial,
    Full,
}

type HashBuckets = HashMap<[u8; 32], Vec<FileEntry>>;

fn hash_stage(
    candidates: Vec<FileEntry>,
    stage: HashStageKind,
    pool: &rayon::ThreadPool,
    cache: Option<&HashCache>,
    control: &ScanControl,
    errors: &mut Vec<DedupError>,
) -> Result<(HashBuckets, bool)> {
    let mut buckets: HashBuckets = HashMap::new();
    let mut to_compute = Vec::new();

    // 1. Cek cache terlebih dahulu secara sekuensial agar tidak ada contention di SQLite.
    for entry in candidates {
        if control.check() == ControlState::Cancelled {
            return Ok((buckets, true));
        }

        let cached = match cache {
            Some(c) => match stage {
                HashStageKind::Partial => c.get_partial(&entry)?,
                HashStageKind::Full => c.get_full(&entry)?,
            },
            None => None,
        };

        if let Some(hash) = cached {
            buckets.entry(hash).or_default().push(entry);
        } else {
            to_compute.push(entry);
        }
    }

    if to_compute.is_empty() {
        return Ok((buckets, false));
    }

    // 2. Hitung hash secara paralel di thread pool rayon terbatas.
    let computed: Vec<(FileEntry, Option<std::io::Result<[u8; 32]>>)> = pool.install(|| {
        to_compute
            .into_par_iter()
            .map(|entry| {
                if control.check() == ControlState::Cancelled {
                    return (entry, None);
                }
                let res = match stage {
                    HashStageKind::Partial => compute_partial_hash(&entry.path, entry.size),
                    HashStageKind::Full => compute_full_hash(&entry.path),
                };
                (entry, Some(res))
            })
            .collect()
    });

    // 3. Kumpulkan hasil & simpan batch ke SQLite cache.
    let mut newly_hashed: Vec<(FileEntry, [u8; 32])> = Vec::new();
    let mut cancelled = control.is_cancelled();

    for (entry, outcome) in computed {
        match outcome {
            None => {
                cancelled = true;
            }
            Some(Ok(hash)) => {
                newly_hashed.push((entry, hash));
            }
            Some(Err(err)) => {
                let reason = err.to_string();
                tracing::warn!(
                    path = %RedactedPath(&entry.path),
                    error = %reason,
                    "gagal menghitung hash berkas, dilewati"
                );
                tracing::debug!(full_path = ?entry.path, error = %reason, "detail error hashing");
                errors.push(DedupError {
                    path: entry.path,
                    reason,
                });
            }
        }
    }

    if let Some(c) = cache {
        let refs: Vec<(&FileEntry, [u8; 32])> = newly_hashed.iter().map(|(e, h)| (e, *h)).collect();
        match stage {
            HashStageKind::Partial => c.put_partial_batch(&refs)?,
            HashStageKind::Full => c.put_full_batch(&refs)?,
        }
    }

    for (entry, hash) in newly_hashed {
        buckets.entry(hash).or_default().push(entry);
    }

    Ok((buckets, cancelled))
}
