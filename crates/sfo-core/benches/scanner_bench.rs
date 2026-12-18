//! Benchmark `criterion` untuk throughput modul `scanner` (T7.6).
//!
//! Jalankan: `cargo bench -p sfo-core --bench scanner_bench`

#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::fs::{self, File};
use std::io::Write;

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use sfo_core::{scan, ScanConfig, ScanControl, ScanFilter, MIN_SIZE_ZERO};
use tempfile::TempDir;

fn bench_scanner_tree(c: &mut Criterion) {
    let counts: [usize; 2] = [1_000, 5_000];
    let mut group = c.benchmark_group("scanner_walk");

    for count in counts {
        let dir = TempDir::new().expect("gagal membuat folder sementara benchmark");
        for i in 0..count {
            let sub = dir.path().join(format!("bucket_{}", i % 20));
            fs::create_dir_all(&sub).expect("gagal membuat subfolder");
            let file_path = sub.join(format!("file_{i:05}.txt"));
            let mut f = File::create(&file_path).expect("gagal membuat berkas");
            f.write_all(b"benchmark").expect("gagal menulis berkas");
        }

        let cfg = ScanConfig::new(vec![dir.path().to_path_buf()])
            .with_filter(ScanFilter::default().with_min_size(MIN_SIZE_ZERO));

        group.throughput(Throughput::Elements(count as u64));
        group.bench_with_input(BenchmarkId::from_parameter(count), &cfg, |b, scan_cfg| {
            b.iter(|| {
                let res = scan(scan_cfg, &ScanControl::new(), None).expect("scan gagal");
                assert_eq!(res.entries.len(), count);
            });
        });
    }

    group.finish();
}

criterion_group!(benches, bench_scanner_tree);
criterion_main!(benches);
