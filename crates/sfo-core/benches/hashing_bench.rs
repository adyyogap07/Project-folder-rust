//! Benchmark `criterion` untuk throughput hashing parsial dan penuh BLAKE3 (T2.10).
//!
//! Jalankan: `cargo bench -p sfo-core --bench hashing_bench`

#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::fs::File;
use std::io::Write;

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use sfo_core::dedup::{compute_full_hash, compute_partial_hash};
use tempfile::TempDir;

fn bench_blake3_hashing(c: &mut Criterion) {
    let dir = TempDir::new().expect("gagal membuat folder sementara benchmark");
    let sizes: [usize; 2] = [1_048_576, 10 * 1_048_576]; // 1 MB dan 10 MB

    let mut group = c.benchmark_group("blake3_hashing");
    for size in sizes {
        let path = dir.path().join(format!("sample_{size}.bin"));
        let mut file = File::create(&path).expect("gagal membuat berkas benchmark");
        let data = vec![0x5Au8; size];
        file.write_all(&data)
            .expect("gagal menulis berkas benchmark");

        group.throughput(Throughput::Bytes(size as u64));

        group.bench_with_input(BenchmarkId::new("partial_4kb_x2", size), &path, |b, p| {
            b.iter(|| compute_partial_hash(p, size as u64).expect("partial hash gagal"));
        });

        group.bench_with_input(BenchmarkId::new("full_stream", size), &path, |b, p| {
            b.iter(|| compute_full_hash(p).expect("full hash gagal"));
        });
    }
    group.finish();
}

criterion_group!(benches, bench_blake3_hashing);
criterion_main!(benches);
