//! Perceptual hash (pHash DCT 64-bit) untuk mendeteksi gambar mirip (T2.11).
//!
//! Mendeteksi gambar yang mirip secara visual meski berbeda ukuran (resize)
//! atau kompresi (JPEG/PNG berbeda), menggunakan DCT-II 32x32 → 8x8 frekuensi rendah.

use std::f64::consts::PI;
use std::path::Path;

use image::imageops::FilterType;
use image::{DynamicImage, ImageReader};
use rayon::prelude::*;

use crate::dedup::full_hash::build_hash_pool;
use crate::dedup::master::{select_master, MasterPolicy};
use crate::error::Result;
use crate::model::{FileEntry, FileKind};

/// Jarak Hamming maksimum default untuk menganggap dua gambar mirip (dari 64 bit).
pub const DEFAULT_PHASH_MAX_DISTANCE: u32 = 8;

/// Grup gambar yang mirip secara perseptual berdasarkan pHash.
#[derive(Debug, Clone)]
pub struct SimilarImageGroup {
    /// Nilai pHash 64-bit dari gambar master.
    pub representative_phash: u64,
    /// Daftar berkas gambar mirip dalam grup.
    pub files: Vec<FileEntry>,
    /// Jarak Hamming masing-masing berkas terhadap master.
    pub distances: Vec<u32>,
    /// Indeks berkas master di dalam `files`.
    pub master: usize,
}

/// Menghitung perceptual hash 64-bit dari berkas gambar di disk.
pub fn compute_image_phash(path: &Path) -> std::result::Result<u64, String> {
    let reader = ImageReader::open(path)
        .map_err(|e| format!("gagal membuka gambar: {e}"))?
        .with_guessed_format()
        .map_err(|e| format!("gagal mendeteksi format gambar: {e}"))?;

    let img = reader
        .decode()
        .map_err(|e| format!("gagal mendekode gambar: {e}"))?;

    Ok(compute_phash_from_image(&img))
}

/// Menghitung perceptual hash 64-bit dari `DynamicImage` di memori.
pub fn compute_phash_from_image(img: &DynamicImage) -> u64 {
    const N: usize = 32;
    const LOW: usize = 8;

    let gray = img
        .resize_exact(N as u32, N as u32, FilterType::Triangle)
        .to_luma8();
    let mut pixels = [0.0f64; N * N];
    for (idx, p) in gray.pixels().enumerate() {
        if idx < pixels.len() {
            pixels[idx] = f64::from(p.0[0]);
        }
    }

    // Hitung koefisien DCT-II 2D untuk blok frekuensi rendah 8x8.
    let mut dct = [0.0f64; LOW * LOW];
    let n_f = N as f64;
    for u in 0..LOW {
        for v in 0..LOW {
            let mut sum = 0.0f64;
            for y in 0..N {
                let cos_y = ((2.0 * (y as f64) + 1.0) * (u as f64) * PI / (2.0 * n_f)).cos();
                for x in 0..N {
                    let cos_x = ((2.0 * (x as f64) + 1.0) * (v as f64) * PI / (2.0 * n_f)).cos();
                    sum += pixels[y * N + x] * cos_x * cos_y;
                }
            }
            let cu = if u == 0 { 1.0 / 2.0f64.sqrt() } else { 1.0 };
            let cv = if v == 0 { 1.0 / 2.0f64.sqrt() } else { 1.0 };
            dct[u * LOW + v] = 0.25 * cu * cv * sum;
        }
    }

    // Median dari 63 koefisien AC (mengecualikan DC `dct[0]` agar tahan perubahan kecerahan global).
    let mut ac: Vec<f64> = dct[1..].to_vec();
    ac.sort_by(|a, b| a.total_cmp(b));
    let median = ac[ac.len() / 2];

    let mut hash: u64 = 0;
    for (i, &coeff) in dct.iter().enumerate() {
        if coeff > median + 1e-9 {
            hash |= 1u64 << i;
        }
    }
    hash
}

/// Menghitung jarak Hamming antara dua pHash 64-bit.
pub const fn hamming_distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// Mencari grup gambar yang mirip secara visual di antara `entries`.
pub fn find_similar_images(
    entries: &[FileEntry],
    max_distance: u32,
    master_policy: &MasterPolicy,
    hash_threads: Option<usize>,
) -> Result<Vec<SimilarImageGroup>> {
    let image_entries: Vec<FileEntry> = entries
        .iter()
        .filter(|e| e.kind == FileKind::Gambar)
        .cloned()
        .collect();

    if image_entries.len() < 2 {
        return Ok(Vec::new());
    }

    let pool = build_hash_pool(hash_threads)?;
    let hashed: Vec<(FileEntry, u64)> = pool.install(|| {
        image_entries
            .into_par_iter()
            .filter_map(|entry| compute_image_phash(&entry.path).ok().map(|h| (entry, h)))
            .collect()
    });

    let n = hashed.len();
    if n < 2 {
        return Ok(Vec::new());
    }

    // Union-Find untuk mengelompokkan gambar dengan jarak Hamming <= `max_distance`.
    let mut parent: Vec<usize> = (0..n).collect();
    for i in 0..n {
        for j in (i + 1)..n {
            if hashed[i].0.file_id == hashed[j].0.file_id {
                continue;
            }
            if hamming_distance(hashed[i].1, hashed[j].1) <= max_distance {
                union(&mut parent, i, j);
            }
        }
    }

    let mut buckets: std::collections::HashMap<usize, Vec<usize>> =
        std::collections::HashMap::new();
    for idx in 0..n {
        let root = find_root(&mut parent, idx);
        buckets.entry(root).or_default().push(idx);
    }

    let mut groups = Vec::new();
    for indices in buckets.into_values() {
        if indices.len() < 2 {
            continue;
        }
        let files: Vec<FileEntry> = indices.iter().map(|&i| hashed[i].0.clone()).collect();
        let phashes: Vec<u64> = indices.iter().map(|&i| hashed[i].1).collect();
        let master = select_master(&files, &[], master_policy);
        let rep_hash = phashes[master];
        let distances = phashes
            .iter()
            .map(|&h| hamming_distance(rep_hash, h))
            .collect();

        groups.push(SimilarImageGroup {
            representative_phash: rep_hash,
            files,
            distances,
            master,
        });
    }

    groups.sort_by_key(|g| std::cmp::Reverse(g.files.len()));
    Ok(groups)
}

fn find_root(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

fn union(parent: &mut [usize], a: usize, b: usize) {
    let ra = find_root(parent, a);
    let rb = find_root(parent, b);
    if ra != rb {
        parent[rb] = ra;
    }
}

#[cfg(test)]
mod tests {
    use image::{ImageBuffer, Rgb};

    use super::*;

    fn gradient_image(w: u32, h: u32) -> DynamicImage {
        let buf = ImageBuffer::from_fn(w, h, |x, y| {
            let r = ((x * 255) / w.max(1)) as u8;
            let g = ((y * 255) / h.max(1)) as u8;
            let b = (((x + y) * 127) / (w + h).max(1)) as u8;
            Rgb([r, g, b])
        });
        DynamicImage::ImageRgb8(buf)
    }

    fn checkerboard_image(w: u32, h: u32) -> DynamicImage {
        let buf = ImageBuffer::from_fn(w, h, |x, y| {
            let v = if ((x / 8) + (y / 8)) % 2 == 0 {
                240
            } else {
                15
            };
            Rgb([v, 255 - v, v])
        });
        DynamicImage::ImageRgb8(buf)
    }

    #[test]
    fn phash_matches_resized_image_and_separates_different_image() {
        let orig = gradient_image(128, 128);
        let resized = orig.resize_exact(64, 64, FilterType::CatmullRom);
        let distinct = checkerboard_image(128, 128);

        let h_orig = compute_phash_from_image(&orig);
        let h_resized = compute_phash_from_image(&resized);
        let h_distinct = compute_phash_from_image(&distinct);

        assert!(hamming_distance(h_orig, h_resized) <= DEFAULT_PHASH_MAX_DISTANCE);
        assert!(hamming_distance(h_orig, h_distinct) > DEFAULT_PHASH_MAX_DISTANCE);
    }
}
