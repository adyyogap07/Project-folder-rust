# Changelog

Seluruh perubahan penting pada proyek **Smart File Organizer & Duplicate Finder (SFO)** dicatat di berkas ini.

## [0.1.0] — Unreleased

### Ditambahkan
- **Workspace Rust (`Cargo.toml`, MSRV 1.85)**: `sfo-core`, `sfo-app`, `sfo-cli` (kerangka), dan `sfo-testdata`.
- **Scanner (`sfo-core::scanner`)**: pemindaian multi-folder berbasis `ignore`, exclude pattern, filter ekstensi, batas ukuran minimum default `1 MB` (dapat diubah ke `1 KB` / `0`), deteksi `FileId`, symlink tidak diikuti default, pause/resume/cancel (`ScanControl`), progres `crossbeam-channel`, dan peringatan jaringan (`SMB`/`NFS`) & `USB`.
- **Duplicate Finder (`sfo-core::dedup`)**: pengelompokan ukuran (konten saja / nama + konten), deteksi hardlink (`FileId`), hash parsial BLAKE3 (4 KB awal + akhir), hash penuh paralel (`rayon`), cache SQLite (`hash_cache`), serta pemilihan master otomatis + aturan lanjutan berbasis folder dan pola nama.
- **Organizer (`sfo-core::organizer`)**: pemetaan 8 kategori yang dapat dikustomisasi, aturan tanggal (`mtime` / `created`, `YYYY/MM` & `YYYY/MM/DD`), sanitasi template (anti `..`, karakter terlarang OS, batas 255 byte/komponen), resolusi konflik `_1`/`_2`, dry-run, serta Profile CRUD + ekspor/impor JSON.
- **Safety, Executor & History (`sfo-core::safety`, `executor`, `history`)**: blacklist folder sistem per OS yang tidak dapat dihapus pengguna, normalisasi `canonicalize`, anti path traversal, cek izin tulis & ruang disk, re-validasi `size`/`mtime`, move lintas volume `copy-verify-delete` dengan `.sfo-tmp`, Trash default, retry Windows file terkunci (`3x`, `200 ms`), SQLite mode WAL + BLOB path non-UTF-8, deteksi `Pending` saat startup, dan Undo per batch.
- **Laporan (`sfo-core::report`)**: ekspor CSV & JSON untuk hasil scan, duplikat, dan organizer.
- **GUI Tauri 2 (`sfo-app`)**: 4 tab (`Organizer`, `Duplicates`, `Riwayat`, `Pengaturan`), tabel preview tervirtualisasi untuk 100.000+ baris, tema terang/gelap, i18n `ID`/`EN`, dialog peringatan jaringan/USB, guard konfirmasi `> 500` file (`"Saya mengerti"`), serta banner pemulihan `Pending`.
- **Packaging, Privasi & Pengujian**: kebijakan privasi 100% lokal tanpa telemetri (`docs/PRIVACY.md`), CI lintas OS + mount `tmpfs` lintas volume + uji offline, generator `sfo-testdata`, benchmark `criterion`, dan workflow rilis `.msi` / `.dmg` / `.AppImage` / `.deb`.
