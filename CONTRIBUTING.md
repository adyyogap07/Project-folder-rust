# Panduan Kontribusi — Smart File Organizer & Duplicate Finder

Terima kasih telah tertarik berkontribusi pada proyek **SFO**!

## 1. Prasyarat Pengembangan

- **Rust toolchain**: versi sesuai [rust-toolchain.toml](rust-toolchain.toml) (`rustfmt` & `clippy` aktif).
- **Linux (Ubuntu/Debian)**:
  ```bash
  sudo apt-get update
  sudo apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev patchelf
  ```
- **Windows (GNU target)**: pastikan MinGW-w64 (`gcc`, `ld`, `dlltool`) tersedia di `PATH`, atau gunakan MSVC Build Tools (C++ workload).

## 2. Alur Kerja & Standar Kode

1. Buat branch baru dari `main` untuk setiap fitur atau perbaikan bug.
2. Patuhi standar kualitas workspace:
   - **Dilarang `unwrap()`, `expect()`, dan `panic!()` di jalur produksi** (`[workspace.lints.clippy]` di [Cargo.toml](Cargo.toml)).
   - Semua log tingkat `INFO` tidak boleh mencatat isi berkas maupun path lengkap pengguna (gunakan `RedactedPath`).
   - Setiap operasi destruktif wajib melewati lapisan `safety`, mendukung `dry-run`, dan memiliki pengujian `tempfile`.
3. Jalankan seluruh pemeriksaan sebelum membuat Pull Request:
   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```
4. Periksa audit dependensi bila menambah crate baru:
   ```bash
   cargo deny check
   ```

## 3. Arsitektur Singkat

Lihat [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) untuk rincian batas modul (`sfo-core`, `sfo-app`, `sfo-cli`, `sfo-testdata`).
