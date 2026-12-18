# DESAIN — Smart File Organizer & Duplicate Finder

Versi: 1.1
Tanggal: 18 Desember 2026
Acuan: PRD.md v1.1

---

## 1. Prinsip Desain

1. **Logika inti terpisah dari UI.** Semua logika berada di library crate murni (`sfo-core`) tanpa dependensi GUI, sehingga dapat dipakai oleh GUI, CLI, dan pengujian.
2. **Aman secara default.** Setiap operasi destruktif melewati lapisan `safety` dan mendukung dry-run.
3. **Best-effort per file.** Satu kegagalan tidak membatalkan batch. Hasil dilaporkan secara lengkap.
4. **Lokal dan privat.** Tidak ada komunikasi jaringan dalam alur inti.
5. **Dapat diuji.** Setiap modul dapat diuji dengan direktori sementara dan dataset buatan.

## 2. Arsitektur Tingkat Tinggi

```
┌──────────────────────────────────────────────────┐
│                 GUI (UI Layer)                   │
│        Tauri 2 (frontend Svelte/React)           │
│        atau Slint (keputusan pada spike)         │
└───────────────────────┬──────────────────────────┘
                        │ Command (UI → core)
                        │ Event   (core → UI: progress, hasil)
┌───────────────────────▼──────────────────────────┐
│           Core Service (library crate)           │
│                                                  │
│  ┌───────────┐  ┌────────────┐  ┌─────────────┐  │
│  │ Scanner   │  │ Organizer  │  │ Dedup       │  │
│  │ walkdir/  │  │ rules,     │  │ size →      │  │
│  │ ignore    │  │ plan       │  │ partial →   │  │
│  │           │  │            │  │ full hash   │  │
│  └───────────┘  └────────────┘  └─────────────┘  │
│                                                  │
│  ┌───────────┐  ┌────────────┐  ┌─────────────┐  │
│  │ Executor  │  │ Safety     │  │ Reporter    │  │
│  │ move/     │  │ guard,     │  │ CSV/JSON    │  │
│  │ copy/     │  │ blacklist, │  │             │  │
│  │ trash     │  │ dry-run    │  │             │  │
│  └───────────┘  └────────────┘  └─────────────┘  │
│                                                  │
│  ┌───────────┐  ┌────────────┐                   │
│  │ Platform  │  │ History    │                   │
│  │ abstraksi │  │ undo log   │                   │
│  │ (inode,   │  │            │                   │
│  │ lock, ACL)│  │            │                   │
│  └───────────┘  └────────────┘                   │
└───────────────────────┬──────────────────────────┘
                        │
┌───────────────────────▼──────────────────────────┐
│  Storage: SQLite (riwayat, profile, hash cache)  │
└──────────────────────────────────────────────────┘
```

Modul `platform` mengisolasi perbedaan antar-OS: pembacaan inode atau file ID, deteksi file terkunci, dan atribut (ACL, xattr).

## 3. Pilihan Teknologi

| Kebutuhan | Pilihan | Catatan |
|---|---|---|
| Bahasa | Rust edisi 2021 atau lebih baru | Ditetapkan sebagai MSRV di `Cargo.toml` |
| GUI | Tauri 2 atau Slint | Keputusan melalui spike |
| Traversal | `ignore` (menghormati pola exclude) | Di atas `walkdir` |
| Paralelisme | `rayon` | Hashing paralel |
| Hash | `blake3` (default), `sha2` (opsional) | |
| Perceptual hash | `image` + `img_hash` | Fase 2 |
| EXIF | `kamadak-exif` | Fase 2 untuk sumber tanggal gambar |
| Database | `rusqlite` | Mode WAL, transaksi per operasi |
| Migrasi DB | Tabel `schema_version` sederhana | Dikelola sendiri, tanpa ORM |
| Serialisasi | `serde`, `serde_json` | Profile dan laporan |
| Logging | `tracing`, `tracing-subscriber` | Log ke file dengan rotasi |
| Error | `thiserror` (library), `anyhow` (binary) | |
| Trash | `trash` | Recycle Bin dan Trash lintas OS |
| Channel | `crossbeam-channel` | Progress dan cancel |
| Pengujian | `cargo test`, `proptest`, `tempfile`, `criterion` | |
| Audit dependensi | `cargo deny`, `cargo audit` | Dijalankan di CI |

## 4. Struktur Project (Cargo Workspace)

```
smart-file-organizer/
├── Cargo.toml                  # workspace
├── deny.toml                   # konfigurasi cargo deny
├── .github/workflows/          # CI: build, test, clippy, deny
├── crates/
│   ├── sfo-core/
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── error.rs
│   │   │   ├── scanner/
│   │   │   │   ├── mod.rs
│   │   │   │   ├── filter.rs       # ekstensi, ukuran, exclude
│   │   │   │   ├── control.rs      # pause, resume, cancel
│   │   │   │   └── progress.rs
│   │   │   ├── organizer/
│   │   │   │   ├── mod.rs
│   │   │   │   ├── category.rs     # pemetaan ekstensi → kategori
│   │   │   │   ├── rules.rs
│   │   │   │   ├── template.rs     # {year}/{ext}/{name}
│   │   │   │   └── plan.rs         # MovePlan
│   │   │   ├── dedup/
│   │   │   │   ├── mod.rs
│   │   │   │   ├── size_group.rs
│   │   │   │   ├── partial_hash.rs
│   │   │   │   ├── full_hash.rs
│   │   │   │   ├── hardlink.rs     # deteksi inode/file ID
│   │   │   │   └── master.rs       # pemilihan master
│   │   │   ├── executor/
│   │   │   │   ├── mod.rs
│   │   │   │   ├── move_op.rs      # rename, dengan fallback lintas volume
│   │   │   │   ├── verify.rs       # copy → verifikasi hash → hapus sumber
│   │   │   │   ├── trash_op.rs
│   │   │   │   └── retry.rs        # retry untuk file terkunci
│   │   │   ├── safety/
│   │   │   │   ├── mod.rs
│   │   │   │   ├── blacklist.rs
│   │   │   │   ├── disk_space.rs
│   │   │   │   └── network_path.rs # deteksi NAS, USB
│   │   │   ├── platform/
│   │   │   │   ├── mod.rs
│   │   │   │   ├── unix.rs
│   │   │   │   └── windows.rs
│   │   │   ├── history/
│   │   │   │   ├── mod.rs
│   │   │   │   ├── schema.rs
│   │   │   │   └── undo.rs
│   │   │   ├── profile.rs
│   │   │   └── report.rs
│   │   ├── benches/                # criterion
│   │   └── tests/                  # integrasi dengan tempfile
│   ├── sfo-cli/                    # binary CLI (Fase 3)
│   └── sfo-app/                    # aplikasi GUI
│       ├── src-tauri/
│       └── src/                    # frontend
├── testdata/                       # generator dataset uji
└── docs/
    ├── PRD.md
    ├── DESAIN.md
    └── TASKS.md
```

## 5. Model Data

```rust
pub struct FileEntry {
    pub path: PathBuf,              // bisa non-UTF-8 (OsString di dalam)
    pub size: u64,
    pub modified: SystemTime,
    pub created: Option<SystemTime>,
    pub kind: FileKind,
    pub file_id: FileId,           // dev+ino (Unix) atau volume+index (Windows)
}

pub enum FileKind { Dokumen, Gambar, Video, Audio, Arsip, Kode, Aplikasi, Lainnya }

pub struct DuplicateGroup {
    pub hash: [u8; 32],
    pub size: u64,
    pub files: Vec<FileEntry>,
    pub master: usize,
    pub hardlinks: Vec<usize>,      // indeks file yang sudah berbagi inode
}

pub struct MovePlan {
    pub from: PathBuf,
    pub to: PathBuf,
    pub rule_id: String,
    pub conflict_resolved: bool,    // true jika sufiks _n ditambahkan
    pub skip_reason: Option<SkipReason>,
}

pub struct OperationLog {
    pub id: i64,
    pub batch_id: i64,              // pengelompokan per eksekusi
    pub timestamp: i64,
    pub op: OpKind,                 // Move, Copy, Trash, Link, Attr
    pub from: PathBuf,
    pub to: Option<PathBuf>,
    pub status: OpStatus,           // Pending, Done, Failed, Undone
    pub error: Option<String>,
}
```

### 5.1 Skema SQLite

```sql
CREATE TABLE schema_version (version INTEGER NOT NULL);

CREATE TABLE batches (
    id INTEGER PRIMARY KEY,
    created_at INTEGER NOT NULL,
    kind TEXT NOT NULL,             -- 'organize' | 'dedupe'
    summary TEXT
);

CREATE TABLE operations (
    id INTEGER PRIMARY KEY,
    batch_id INTEGER NOT NULL REFERENCES batches(id),
    timestamp INTEGER NOT NULL,
    op_kind TEXT NOT NULL,
    src BLOB NOT NULL,              -- BLOB agar path non-UTF-8 tetap aman
    dst BLOB,
    status TEXT NOT NULL,
    error TEXT
);

CREATE TABLE profiles (
    id INTEGER PRIMARY KEY,
    name TEXT UNIQUE NOT NULL,
    rules_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE hash_cache (
    path BLOB PRIMARY KEY,
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    file_id BLOB NOT NULL,
    partial_hash BLOB,
    full_hash BLOB
);
```

Catatan: path disimpan sebagai BLOB agar nama non-UTF-8 tidak hilang. Mode WAL diaktifkan untuk performa dan ketahanan.

## 6. Alur Data Utama

### 6.1 Duplicate Finder

```
Pilih folder
   ↓
Safety: cek blacklist, cek jaringan/USB (beri peringatan)
   ↓
Scan (ignore) → daftar FileEntry (path, size, mtime, file_id)
   ↓
Filter ukuran minimum (default 1 MB)
   ↓
Kelompok berdasarkan ukuran → buang grup berukuran tunggal
   ↓
Deteksi hardlink (file_id sama) → tandai, tidak dihitung duplikat
   ↓
Hash parsial (4 KB awal + 4 KB akhir, BLAKE3) → buang yang unik
   ↓
Hash penuh (BLAKE3, paralel) → grup duplikat final
   ↓
Pilih master (prioritas folder → tertua → nama paling bersih)
   ↓
Tampilkan di UI → pengguna memilih aksi
   ↓
Safety check ulang (file masih ada, ukuran dan mtime tidak berubah)
   ↓
Dry-run atau eksekusi → Executor → History
```

Safety check ulang penting karena ada jeda antara scan dan eksekusi. Jika ukuran atau mtime berubah, file dilewati dan ditandai "perlu scan ulang".

### 6.2 Organizer

```
Pilih folder + profile/aturan
   ↓
Scan → untuk setiap file, terapkan aturan → MovePlan
   ↓
Deteksi konflik nama → tambah sufiks _1, _2 (conflict_resolved = true)
   ↓
Preview tabel (dari → ke), pengguna centang atau lewati baris
   ↓
Dry-run (opsional) atau eksekusi
   ↓
Executor per file, dicatat ke operations dengan batch_id
   ↓
Ringkasan hasil: berhasil, dilewati, gagal (dengan alasan)
```

### 6.3 Eksekusi Move Lintas Volume

```
Coba rename()
   ├─ berhasil → selesai
   └─ gagal dengan EXDEV / ERROR_NOT_SAME_DEVICE
        ↓
      copy ke tujuan (sementara, nama .sfo-tmp)
        ↓
      verifikasi hash BLAKE3 sumber == tujuan
        ↓ cocok
      atribut (mtime, permission, ACL/xattr jika ada)
        ↓
      rename .sfo-tmp → nama final
        ↓
      hapus sumber
        ↓
      catat di history
        ↓ gagal di tahap mana pun
      hapus .sfo-tmp, sumber tidak disentuh, catat error
```

### 6.4 Retry File Terkunci (Windows)

Jika rename atau hapus gagal dengan error sharing violation:
- Tunggu 200 ms, lalu coba lagi.
- Maksimal 3 percobaan (total jeda sekitar 1 detik).
- Jika masih gagal, lewati file dan catat di laporan sebagai "terkunci".

## 7. Model Konkurensi dan Pembatalan

- Scanner berjalan di thread sendiri dan mengirim progress lewat `crossbeam-channel`.
- Hashing menggunakan `rayon` dengan thread pool terbatas (default: jumlah core dikurangi satu).
- Pause dan cancel dikendalikan lewat `ScanControl` berisi `AtomicBool` dan `Condvar`. Pengecekan dilakukan di tiap batch file, bukan per byte, agar overhead kecil.
- Cancel selalu membiarkan file yang sedang diproses selesai, lalu berhenti dengan rapi. Tidak ada file yang tertinggal setengah jalan.

## 8. Antarmuka Pengguna

### 8.1 Layout Utama

```
┌────────────────────────────────────────────────────────────┐
│ [Organizer] [Duplicates] [Riwayat] [Pengaturan]      🌙 ID │
├────────────────────────────────────────────────────────────┤
│ Folder: [~/Downloads          ] [Tambah…]  [▶ Scan]         │
│ Lewati file < [1 MB ▾]   Exclude: [node_modules, .git]     │
│                                                            │
│ Aturan: ☑ Jenis   ☑ Tanggal [mtime ▾] [YYYY/MM ▾]  ☐ Regex  │
│                                                            │
│ Preview (234 file, 3 dilewati):                            │
│ ☑ foto.jpg      → Gambar/2026/12/foto.jpg                  │
│ ☑ laporan.pdf   → Dokumen/2026/11/laporan_1.pdf  (konflik) │
│ ☐ setup.exe     → Aplikasi/…  (dilewati: sistem)           │
│                                                            │
│ Progress ███████░░░  72%  · 1.240 file/dtk      [⏸] [✕]    │
│                                                            │
│                  [Batal]  [Dry-run]  [Jalankan]            │
└────────────────────────────────────────────────────────────┘
```

### 8.2 Tab Duplicates

```
Grup 1 · 3 file · 45 MB per file · dapat dibebaskan 90 MB
  ◉ ~/Documents/foto.jpg          (master: folder prioritas)
  ○ ~/Downloads/foto (1).jpg      [Trash]
  ○ ~/Desktop/foto - copy.jpg     [Trash]
  ⛓ ~/Pictures/foto_link.jpg      (hardlink, tidak dihitung)

[Pilih master otomatis] [Trash yang dicentang] [Ganti dengan hardlink ⚠]
```

### 8.3 Tab Riwayat

```
Batch #42 · Organizer · 18 Des 2026 14:20 · 230 berhasil, 4 gagal
  [Lihat detail]  [Undo batch ini]
```

Undo bekerja per batch. Undo per file dapat ditambahkan di kemudian hari.

### 8.4 Dialog Konfirmasi

Setiap aksi destruktif menampilkan ringkasan: jumlah file, total ukuran, dan tujuan. Tombol konfirmasi tidak aktif sebelum pengguna memilih "Saya mengerti" bila jumlah file lebih dari 500.

## 9. Keamanan dan Penanganan Error

### 9.1 Lapisan Safety

Setiap operasi destruktif melewati `safety` dengan urutan pengecekan:

1. Path berada di blacklist sistem? Jika ya, tolak.
2. Path adalah symlink? Jika ya dan tidak diizinkan, lewati.
3. Path di jaringan atau USB? Beri peringatan.
4. Izin tulis tersedia? Jika tidak, lewati dan catat.
5. Ruang disk cukup untuk operasi copy-verify? Jika tidak, tolak.
6. Ukuran dan mtime sama dengan saat scan? Jika tidak, lewati dan minta scan ulang.

### 9.2 Blacklist Default

- Windows: `C:\Windows`, `C:\Program Files`, `C:\Program Files (x86)`, `C:\ProgramData`.
- macOS: `/System`, `/Library`, `/usr`, `/bin`, `/sbin`, `/private`.
- Linux: `/usr`, `/bin`, `/sbin`, `/lib`, `/etc`, `/boot`, `/proc`, `/sys`, `/dev`, `/var`.

Pengguna tidak dapat menghapus daftar ini. Menambah pengecualian memerlukan konfirmasi khusus dan dicatat.

### 9.3 Prinsip Penghapusan

- Default aksi hapus adalah Trash. `remove_file` hanya digunakan untuk file sementara milik aplikasi (`.sfo-tmp`).
- Tidak ada penghapusan rekursif folder kecuali folder kosong yang dibuat oleh aplikasi sendiri pada operasi move.
- Hardlink hanya dibuat setelah verifikasi hash penuh dan konfirmasi terpisah.

### 9.4 Integritas Data

- Setiap operasi file dan penulisan riwayat berada dalam urutan yang dijamin: catat `Pending`, jalankan operasi, ubah status menjadi `Done` atau `Failed`.
- Jika aplikasi berhenti di tengah, operasi `Pending` dideteksi saat startup dan ditampilkan untuk diperiksa pengguna.
- Path disimpan sebagai BLOB agar nama non-UTF-8 tidak rusak.

### 9.5 Error

- Semua error dibungkus dengan tipe `thiserror` di `sfo-core`, dan diterjemahkan menjadi pesan yang dapat dibaca di UI.
- Panic tidak diizinkan di jalur produksi. `unwrap` dilarang lewat lint `clippy`.

## 10. Keamanan Input dan CLI

- Semua path dinormalisasi (`canonicalize`) sebelum pengecekan blacklist.
- Pengecekan path traversal: path hasil tidak boleh keluar dari folder tujuan yang dipilih.
- Pola template (`{year}/{ext}/{name}`) disanitasi: karakter `..`, separator ganda, dan karakter terlarang OS dihapus.
- Nama file yang dihasilkan dari template dibatasi panjangnya sesuai batas OS (255 byte per komponen).
- Mode CLI memerlukan flag eksplisit untuk operasi destruktif (`--execute`). Default selalu dry-run.

## 11. Privasi dan Observabilitas

- Log tingkat default hanya mencatat jumlah dan status, tidak mencatat isi file.
- Path lengkap hanya masuk log pada tingkat `debug`, dan tidak dikirim ke mana pun.
- Pengguna dapat menghapus seluruh log dan riwayat dari menu Pengaturan.
- Tidak ada telemetri default.

## 12. Strategi Pengujian

| Jenis | Cakupan | Alat |
|---|---|---|
| Unit | Aturan organizer, template, penamaan konflik, master | `cargo test` |
| Integrasi | Scan, dedup, organizer, executor dengan folder sementara | `tempfile` |
| Properti | Hash parsial tidak pernah menghasilkan false negative untuk file identik. Template selalu menghasilkan path valid | `proptest` |
| Performa | Throughput scan dan hash | `criterion` |
| Keamanan | Path traversal, symlink loop, nama non-UTF-8, permission error | Test khusus dan fuzzing ringan |
| Lintas volume | Move antar drive, termasuk verifikasi hash dan pembersihan `.sfo-tmp` saat gagal | Test dengan mount tambahan di CI |
| Crash recovery | Simulasi berhenti di tengah operasi, lalu pemeriksaan status `Pending` saat startup | Test integrasi |
| Manual | Windows, macOS, Ubuntu dengan dataset nyata; nama Unicode; path panjang di Windows | Checklist manual |

### 12.1 Dataset Uji

Dibuat dengan generator di `testdata/` dan mencakup:
- File identik, hampir identik, dan berbeda satu byte.
- Hardlink dan symlink (termasuk symlink loop).
- Nama Unicode, nama dengan spasi, nama non-UTF-8 (Unix).
- Path panjang (di atas 260 karakter di Windows).
- File terkunci (Windows).
- Gambar dengan EXIF dan tanpa EXIF.

## 13. Observasi Lintas Platform

| Aspek | Windows | macOS | Linux |
|---|---|---|---|
| File ID | Volume serial + file index | dev + ino | dev + ino |
| Lock | Sharing violation | Umumnya tidak terkunci | Umumnya tidak terkunci |
| Trash | Recycle Bin | Trash | Freedesktop trash |
| Atribut | ACL | xattr, ACL | xattr, ACL |
| Case sensitivity | Tidak sensitif (default) | Tidak sensitif (default) | Sensitif |

Perbedaan case sensitivity perlu diperhitungkan saat deteksi konflik nama dan saat membandingkan path di blacklist.

## 14. Keputusan Desain yang Tercatat

| # | Keputusan | Alasan |
|---|---|---|
| D1 | Hash default BLAKE3 | Cepat dan aman. SHA-256 tersedia untuk kebutuhan verifikasi |
| D2 | Ukuran minimum default 1 MB | Mengurangi noise dari file kecil. Dapat diubah |
| D3 | Symlink tidak diikuti secara default | Mencegah loop dan operasi di luar folder pilihan |
| D4 | Hardlink tidak dihitung sebagai duplikat | Tidak menghemat ruang, sehingga laporan tetap jujur |
| D5 | Undo per batch | Lebih sederhana dan lebih aman dibanding undo per file pada MVP |
| D6 | Path disimpan sebagai BLOB | Menghindari kehilangan nama non-UTF-8 |
| D7 | Trash sebagai default hapus | Memberi jaring pengaman bagi pengguna |
| D8 | CLI default dry-run | Mencegah operasi destruktif tanpa sengaja di skrip |
