# Baseline Benchmark Performa (T7.6)

Dokumen ini mencatat cara menjalankan benchmark `criterion` dan tabel baseline per rilis sesuai PRD bagian 6 & DESAIN bagian 12.

## Cara Menjalankan

```powershell
cargo bench -p sfo-core --bench scanner_bench
cargo bench -p sfo-core --bench hashing_bench
```

## Target Non-Fungsional (PRD Bagian 6)

- **Scanner**: 100.000 file dalam `< 2 menit` pada SSD (tahap ukuran, tanpa hash).
- **Memori**: `< 300 MB` untuk 100.000 file.

## Catatan Baseline Rilis

| Versi | OS / Hardware | `scanner_walk/5000` | `partial_4kb_x2` (10 MB) | `full_stream` (10 MB) | Catatan |
|---|---|---|---|---|---|
| `0.1.0` | *(isi setelah dijalankan pada perangkat target rilis)* | *TBD* | *TBD* | *TBD* | Baseline awal sebelum rilis 0.1.0 |
