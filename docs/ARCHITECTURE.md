# Arsitektur Sistem — Smart File Organizer & Duplicate Finder

Ringkasan arsitektur untuk kontributor, disarikan dari [DESAIN.md](../DESAIN.md) dan implementasi aktual di repositori.

---

## 1. Prinsip Arsitektur

1. **Pemisahan Core dan UI**: seluruh logika bisnis berada di library crate murni `sfo-core` tanpa ketergantungan GUI, sehingga dapat dipakai bersama oleh `sfo-app`, `sfo-cli`, dan integration test.
2. **Aman secara Default**: `ExecutionConfig::default().dry_run` bernilai `true`; seluruh operasi destruktif melewati lapisan `safety` dan konfirmasi eksplisit.
3. **Best-effort per Berkas**: kegagalan pada satu berkas (misalnya terkunci atau izin ditolak) dicatat sebagai `Failed` atau `NeedsRescan` tanpa menghentikan berkas lain dalam batch.
4. **Lokal & Privat**: nol komunikasi jaringan pada alur inti dan nol telemetri default.

## 2. Struktur Cargo Workspace

```text
├── Cargo.toml                  # Workspace (edition 2021, MSRV 1.85, lint produksi anti-panic)
├── deny.toml                   # Kebijakan lisensi & audit cargo-deny
├── crates/
│   ├── sfo-core/               # Library inti (tanpa dependensi GUI)
│   │   ├── src/
│   │   │   ├── error.rs        # SfoError (thiserror)
│   │   │   ├── logging.rs      # tracing + RedactedPath (privasi path pada level INFO)
│   │   │   ├── model.rs        # FileEntry, FileKind
│   │   │   ├── platform/       # FileId (dev+ino / volume+index), lock, cross-device, xattr/mtime
│   │   │   ├── scanner/        # WalkBuilder (ignore), ScanFilter, ScanControl, crossbeam progress
│   │   │   ├── organizer/      # CategoryMap, OrganizerRules, sanitizer template, MovePlan
│   │   │   ├── dedup/          # size_group -> hardlink -> partial BLAKE3 -> rayon full BLAKE3 -> HashCache
│   │   │   ├── safety/         # SystemBlacklist, normalize_path, traversal, izin tulis, disk space, freshness
│   │   │   ├── executor/       # move_op, copy_verify_replace (.sfo-tmp), trash_op, retry
│   │   │   ├── history/        # HistoryStore (SQLite WAL, BLOB path, migrasi), undo_batch
│   │   │   ├── profile.rs      # OrganizerProfile & ekspor/impor JSON
│   │   │   └── report.rs       # Ekspor laporan CSV & JSON
│   │   ├── benches/            # Benchmark criterion (scanner_bench, hashing_bench)
│   │   └── tests/              # Uji integrasi, keamanan, fuzzing proptest, lintas volume, offline
│   ├── sfo-app/                # GUI Tauri 2 (AppState, AppBridge, commands, frontend ui/)
│   └── sfo-cli/                # Kerangka CLI (Fase 3)
└── testdata/                   # Crate sfo-testdata (generator dataset uji resmi)
```

## 3. Alur Data Utama

- **Scanner → Organizer**: `scanner::scan` menghasilkan `Vec<FileEntry>` (termasuk `FileId` dan `PathBuf` yang aman untuk non-UTF-8). `organizer::build_plan` memetakan aturan dan menghasilkan `OrganizePlan` (dry-run) lengkap dengan resolusi konflik `_1`, `_2`.
- **Scanner → Duplicate Finder**: `dedup::find_duplicates` menyaring melalui 4 tahap berurutan: pengelompokan ukuran (atau ukuran+nama) → pemisahan hardlink (`FileId`) → hash parsial BLAKE3 (4 KB awal + akhir) → hash penuh BLAKE3 paralel (`rayon`) dengan cache SQLite (`hash_cache`).
- **Safety → Executor → History**: sebelum setiap move atau Trash, `safety` memverifikasi blacklist (`canonicalize`), batas folder tujuan, izin tulis, ruang disk, serta kesamaan ukuran & `mtime` dengan hasil scan. `executor` mencatat `Pending` ke SQLite sebelum aksi, menjalankan operasi (dengan fallback `copy_verify_replace` bila `EXDEV`/`ERROR_NOT_SAME_DEVICE`), lalu memperbarui status menjadi `Done` atau `Failed`.

## 4. Jembatan GUI (`sfo-app`)

- `state.rs` & `bridge.rs` menjaga seluruh kontrak command/event dan state sesi (termasuk slice pagination untuk tabel 100.000 baris dan guard konfirmasi `> 500` file) tetap murni Rust dan dapat diuji via `cargo test` tanpa display server.
- `commands.rs` meneruskan `#[tauri::command]` ke `AppBridge` dan memancarkan `UiEvent` ke frontend `ui/` melalui event `"sfo://event"`.

## 5. Standar Kualitas Kode

- `[workspace.lints.clippy]` di `Cargo.toml` melarang `unwrap_used`, `expect_used`, dan `panic` di jalur produksi (diizinkan hanya pada test lewat `clippy.toml`).
- `std::fs::remove_file` hanya dipakai di satu titik (`executor::verify::cleanup_tmp_file`) dan menolak berkas apa pun selain `.sfo-tmp` milik aplikasi.
- CI GitHub Actions memverifikasi `rustfmt`, `clippy -D warnings`, test di Ubuntu/macOS/Windows (termasuk dua mount `tmpfs` untuk uji lintas volume di Linux), `cargo test -p sfo-core --offline`, `cargo-deny`, dan `cargo-audit`.
