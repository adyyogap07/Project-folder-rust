# Smart File Organizer & Duplicate Finder (SFO)

Aplikasi desktop lintas platform (Windows, macOS, Linux) berbasis **Rust** untuk merapikan folder secara otomatis (**Organizer**) dan menemukan serta membersihkan berkas duplikat (**Duplicate Finder**) secara lokal, aman, dan dapat dibatalkan (**Undo**).

## Fitur Utama

- **Pemindaian Cepat & Aman (`scanner`)**:
  - Mendukung multi-folder, pola pengecualian bergaya `.gitignore`, filter ekstensi, dan batas ukuran minimum (default `1 MB`, dapat diubah ke `1 KB` atau `0 B`).
  - Symlink tidak diikuti secara default; mendukung kontrol `pause`, `resume`, dan `cancel` yang menyelesaikan berkas aktif sebelum berhenti.
  - Peringatan otomatis untuk path jaringan (`SMB`/`NFS`/UNC) dan media eksternal (`USB`).
- **Organizer (`organizer`)**:
  - Pengelompokan berdasarkan jenis berkas (`Dokumen`, `Gambar`, `Video`, `Audio`, `Arsip`, `Kode`, `Aplikasi`, `Lainnya`), tanggal (`YYYY/MM` atau `YYYY/MM/DD`), dan template kustom (`{category}/{year}/{month}/{day}/{ext}/{name}`).
  - Preview wajib ("dari → ke"), **Dry-run**, resolusi konflik nama otomatis (`_1`, `_2`, dst., tidak pernah menimpa), serta simpan/muat/impor/ekspor **Profile**.
- **Duplicate Finder (`dedup`)**:
  - Pipeline bertingkat: pengelompokan ukuran → deteksi hardlink (`FileId`, tidak dihitung duplikat) → hash parsial BLAKE3 (4 KB awal + 4 KB akhir) → hash penuh BLAKE3 paralel (`rayon`) dengan cache SQLite (`hash_cache`).
  - Pemilihan berkas **master** otomatis (folder prioritas, tertua, nama paling bersih, serta aturan folder/pola nama lanjutan) dan penghapusan aman ke **Recycle Bin / Trash**.
- **Keamanan, Eksekutor Lintas Volume, & Undo (`safety`, `executor`, `history`)**:
  - Blacklist folder sistem per OS yang tidak dapat dihapus pengguna, normalisasi path (`canonicalize`), anti path traversal, cek ruang disk, serta re-validasi ukuran & `mtime` sebelum eksekusi.
  - Move lintas volume memakai `copy → verifikasi hash BLAKE3 → salin atribut → rename → hapus sumber` melalui berkas sementara `.sfo-tmp`.
  - Riwayat tersimpan di SQLite (mode WAL, path sebagai BLOB lossless untuk nama non-UTF-8), mendukung **Undo per batch** dan deteksi operasi `Pending` setelah crash.
- **Ekspor Laporan (`report`)**: ekspor CSV dan JSON untuk hasil scan, duplikat, dan organizer.

## Prasyarat & Instalasi dari Sumber

1. **Rust toolchain** minimal versi **1.85.0** (didefinisikan di `rust-toolchain.toml` dan `Cargo.toml`).
2. **Khusus Linux (Ubuntu/Debian)** untuk membangun GUI Tauri 2 (`sfo-app`):
   ```bash
   sudo apt-get update
   sudo apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev patchelf
   ```
3. **Menjalankan Aplikasi GUI**:
   ```bash
   cargo run -p sfo-app
   ```
4. **Menjalankan Pengujian & Pemeriksaan Kualitas**:
   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```
5. **Membuat Dataset Uji Manual**:
   ```bash
   cargo run -p sfo-testdata -- ./tmp-sfo-testdata
   ```

## Penggunaan Dasar

1. Buka tab **Organizer** atau **Duplicates**, lalu klik **Tambah…** untuk memilih satu atau beberapa folder sumber.
2. Atur batas ukuran minimum (`1 MB`, `1 KB`, atau `0 B`) dan pola *exclude* (mis. `node_modules, .git`), lalu klik **▶ Scan**.
3. Di tab **Organizer**: atur aturan, pilih folder tujuan, klik **Buat Preview**, cek tabel preview, jalankan **Dry-run**, lalu klik **Jalankan**.
4. Di tab **Duplicates**: klik **Cari Duplikat**, tinjau atau ubah **Master** per grup, lalu klik **Trash yang dicentang**.
5. Di tab **Riwayat**: lihat detail batch atau klik **Undo batch ini** untuk mengembalikan berkas.

## Privasi

Seluruh pemrosesan dilakukan **100% secara lokal** tanpa koneksi jaringan pada alur inti dan tanpa telemetri default. Detail lengkap tersedia di [docs/PRIVACY.md](docs/PRIVACY.md).

## Batasan Saat Ini

- **Pengenalan gambar mirip (pHash)**, **tanggal EXIF**, **aturan regex**, **penggantian duplikat dengan hardlink**, **CLI penuh (`sfo-cli`)**, **folder watcher**, dan **auto-update** dijadwalkan pada tahap lanjutan sesuai [TASKS.md](TASKS.md).
- **Pemulihan otomatis dari Trash saat Undo** didukung pada Windows dan Linux (Freedesktop Trash); di macOS pemulihan dari Finder Trash perlu dilakukan secara manual dari Trash.
- **Tidak ada sinkronisasi cloud**, fitur AI/pengenalan wajah, maupun pemulihan berkas yang sudah dihapus permanen di luar aplikasi.

## Dokumentasi Terkait

- [Panduan Pengguna](docs/USER-GUIDE.md)
- [Arsitektur Proyek](docs/ARCHITECTURE.md)
- [Kebijakan Privasi](docs/PRIVACY.md)
- [Baseline Benchmark](docs/BENCHMARKS.md) & [Checklist Uji Manual](docs/MANUAL-TEST-CHECKLIST.md)
