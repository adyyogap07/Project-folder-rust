# TASKS — Smart File Organizer & Duplicate Finder

Versi: 1.1
Tanggal: 18 Desember 2026
Acuan: PRD.md v1.1 dan DESAIN.md v1.1

Legenda status: `[ ]` belum, `[~]` sedang dikerjakan, `[x]` selesai.
Prioritas: **P0** wajib MVP, **P1** penting, **P2** Fase 2 atau 3.

---

## Epik 0 — Setup Proyek

- [x] **T0.1** (P0) Buat Cargo workspace dengan crate `sfo-core`, `sfo-cli` (kerangka), dan `sfo-app` (kerangka)
- [x] **T0.2** (P0) Tetapkan MSRV di `Cargo.toml` dan `rust-toolchain.toml`
- [x] **T0.3** (P0) Setup CI GitHub Actions: build, test, `clippy`, `rustfmt --check` di Windows, macOS, dan Linux
- [x] **T0.4** (P0) Konfigurasi `clippy` dengan lint `unwrap_used` dan `expect_used` sebagai error di jalur produksi
- [x] **T0.5** (P0) Konfigurasi `rustfmt`, `.editorconfig`, dan `.gitattributes`
- [x] **T0.6** (P0) Setup `cargo deny` dan `cargo audit` di CI, dengan `deny.toml`
- [x] **T0.7** (P0) Setup logging `tracing` dengan level default yang tidak mencatat isi atau path lengkap
- [x] **T0.8** (P1) Buat generator dataset uji di `testdata/` (lihat T7.1)
- [x] **T0.9** (P1) Tulis `CONTRIBUTING.md` dan template issue

## Epik 1 — Core: Scanner

- [x] **T1.1** (P0) Implementasi scanner dengan `ignore`, dukungan exclude pattern dan filter ekstensi
- [x] **T1.2** (P0) Filter ukuran minimum dengan default 1 MB, dapat diubah ke 1 KB atau 0
- [x] **T1.3** (P0) Symlink tidak diikuti secara default, dengan opsi eksplisit untuk mengikuti
- [x] **T1.4** (P0) Tangani path non-UTF-8 (`OsString`), nama panjang, dan permission error tanpa crash
- [x] **T1.5** (P0) Progress reporting lewat `crossbeam-channel`: jumlah file, total ukuran, file per detik
- [x] **T1.6** (P0) Kontrol pause, resume, dan cancel lewat `ScanControl`. Cancel menyelesaikan file yang sedang diproses
- [x] **T1.7** (P0) Ambil `FileId` (dev+ino di Unix, volume serial+file index di Windows) untuk setiap file
- [x] **T1.8** (P1) Deteksi path jaringan (SMB, NFS) dan USB, lalu kirim peringatan ke UI
- [x] **T1.9** (P0) Unit test dan integrasi dengan `tempfile`

## Epik 2 — Core: Duplicate Finder

- [x] **T2.1** (P0) Kelompokkan file berdasarkan ukuran, buang grup berukuran tunggal
- [x] **T2.2** (P0) Deteksi hardlink berdasarkan `FileId`, tandai sebagai `hardlinks`, dan tidak menghitung sebagai duplikat
- [x] **T2.3** (P0) Hash parsial BLAKE3 (4 KB awal dan 4 KB akhir)
- [x] **T2.4** (P0) Hash penuh BLAKE3 secara paralel dengan `rayon` dan thread pool terbatas
- [x] **T2.5** (P0) Pemilihan master: folder prioritas, lalu tertua, lalu nama paling bersih
- [x] **T2.6** (P0) Opsi pencocokan: konten saja, atau nama dan konten
- [x] **T2.7** (P0) Cache hash di SQLite (`hash_cache`) dengan validasi `size`, `mtime`, dan `file_id`
- [x] **T2.8** (P0) Property test: hash parsial tidak pernah menghasilkan false negative untuk file identik
- [x] **T2.9** (P0) Test akurasi pada dataset uji: nol false positive
- [x] **T2.10** (P1) Benchmark `criterion` untuk throughput hashing dan dicatat sebagai baseline
- [x] **T2.11** (P2) Perceptual hash (pHash) untuk gambar mirip (Fase 2)

## Epik 3 — Core: Organizer

- [x] **T3.1** (P0) Pemetaan ekstensi ke kategori (Dokumen, Gambar, Video, Audio, Arsip, Kode, Aplikasi, Lainnya), dapat dikonfigurasi
- [x] **T3.2** (P0) Aturan tanggal berdasarkan mtime, dengan pilihan format `YYYY/MM` dan `YYYY/MM/DD`
- [x] **T3.3** (P0) Template path dengan placeholder `{year}`, `{month}`, `{day}`, `{ext}`, `{name}`, `{category}`
- [x] **T3.4** (P0) Sanitasi template: hapus `..`, separator ganda, dan karakter terlarang OS
- [x] **T3.5** (P0) Pembuat `MovePlan` dengan `skip_reason` untuk file yang dilewati
- [x] **T3.6** (P0) Deteksi konflik nama dengan sufiks `_1`, `_2`, dan seterusnya. File tidak pernah ditimpa
- [x] **T3.7** (P0) Dry-run: hasilkan rencana tanpa eksekusi
- [x] **T3.8** (P0) Batasi panjang nama hasil template ke 255 byte per komponen
- [x] **T3.9** (P1) Aturan tanggal dari EXIF untuk gambar (opsi, bukan default)
- [x] **T3.10** (P2) Aturan regex sederhana (Fase 2)
- [x] **T3.11** (P2) Profile: simpan, muat, dan ubah aturan di tabel `profiles` (Fase 2)

## Epik 4 — Core: Executor, Safety, dan History

### 4A Safety

- [x] **T4.1** (P0) Blacklist folder sistem per OS, tidak dapat diubah pengguna
- [x] **T4.2** (P0) Normalisasi path (`canonicalize`) sebelum pengecekan blacklist dan traversal
- [x] **T4.3** (P0) Pengecekan path traversal: hasil path harus berada di dalam folder tujuan
- [x] **T4.4** (P0) Pengecekan izin tulis sebelum operasi
- [x] **T4.5** (P0) Pengecekan ruang disk cukup untuk copy-verify lintas volume
- [x] **T4.6** (P0) Safety check ulang sebelum eksekusi: ukuran dan mtime harus sama dengan saat scan, jika tidak lewati dan tandai "perlu scan ulang"
- [x] **T4.7** (P1) Peringatan untuk path jaringan atau USB (berbagi dengan T1.8)

### 4B Executor

- [x] **T4.8** (P0) Move dengan `rename`, dengan fallback lintas volume saat error `EXDEV` atau `ERROR_NOT_SAME_DEVICE`
- [x] **T4.9** (P0) Copy-verify-delete lintas volume: copy ke `.sfo-tmp`, verifikasi BLAKE3, atribut, rename, lalu hapus sumber
- [x] **T4.10** (P0) Sumber tidak pernah dihapus sebelum hash tujuan cocok
- [x] **T4.11** (P0) Jika gagal di tahap mana pun, hapus `.sfo-tmp` dan biarkan sumber utuh
- [x] **T4.12** (P0) Trash sebagai aksi hapus default lewat crate `trash`
- [x] **T4.13** (P0) Retry untuk file terkunci di Windows: 3 percobaan dengan jeda 200 ms, lalu lewati dan catat
- [x] **T4.14** (P0) Eksekusi per file (best-effort): satu kegagalan tidak membatalkan batch
- [x] **T4.15** (P1) Pertahankan mtime, permission (Unix), dan jika memungkinkan ACL dan xattr saat move
- [x] **T4.16** (P1) Hardlink sebagai pengganti duplikat, hanya setelah verifikasi hash penuh dan konfirmasi terpisah (Fase 2)
- [x] **T4.17** (P0) Pastikan `remove_file` hanya dipakai untuk file `.sfo-tmp` milik aplikasi

### 4C History dan Undo

- [x] **T4.18** (P0) Skema SQLite: `schema_version`, `batches`, `operations`, `profiles`, `hash_cache`
- [x] **T4.19** (P0) Migrasi sederhana berbasis `schema_version`
- [x] **T4.20** (P0) Mode WAL dan transaksi per operasi
- [x] **T4.21** (P0) Path disimpan sebagai BLOB, uji dengan nama non-UTF-8
- [x] **T4.22** (P0) Alur status: `Pending` → `Done` atau `Failed`, dan `Undone` saat undo
- [x] **T4.23** (P0) Deteksi operasi `Pending` saat startup dan tampilkan untuk diperiksa pengguna
- [x] **T4.24** (P0) Undo per batch: balik move dan rename, pulihkan atribut, dan cek konflik sebelum undo
- [x] **T4.25** (P1) Undo untuk operasi Trash, dengan pemulihan dari Trash bila memungkinkan
- [x] **T4.26** (P1) Pembersihan riwayat dari Pengaturan

## Epik 5 — GUI (Tauri 2 atau Slint)

### 5A Keputusan dan Setup

- [x] **T5.1** (P0) Spike 1–2 hari: bandingkan Tauri 2 dan Slint (kinerja daftar 100.000 baris, ukuran binary, pengalaman native). Hasilnya dicatat sebagai keputusan
- [x] **T5.2** (P0) Setup proyek GUI sesuai keputusan T5.1
- [x] **T5.3** (P0) Jembatan UI ke core: command (UI → core) dan event (core → UI) untuk progress dan hasil

### 5B Layout dan Halaman

- [x] **T5.4** (P0) Layout utama dengan empat tab: Organizer, Duplicates, Riwayat, Pengaturan
- [x] **T5.5** (P0) Pemilihan folder (multi-folder), exclude pattern, dan filter ukuran minimum
- [x] **T5.6** (P0) Peringatan untuk path jaringan dan USB (dialog dengan opsi lanjut atau batal)

### 5C Tab Organizer

- [x] **T5.7** (P0) Checklist aturan (jenis, tanggal), pilihan sumber tanggal, dan template
- [x] **T5.8** (P0) Tabel preview "dari → ke" dengan centang per baris dan indikator konflik serta skip
- [x] **T5.9** (P0) Tombol Dry-run dan Jalankan dengan dialog konfirmasi
- [x] **T5.10** (P0) Ringkasan hasil: berhasil, dilewati, gagal (dengan alasan)

### 5D Tab Duplicates

- [x] **T5.11** (P0) Daftar grup duplikat dengan total ruang yang dapat dibebaskan
- [x] **T5.12** (P0) Pilih master per grup, dan tombol "pilih master otomatis"
- [x] **T5.13** (P0) Tandai hardlink secara visual, tidak dihitung sebagai duplikat
- [x] **T5.14** (P0) Aksi massal: Trash yang dicentang
- [x] **T5.15** (P1) Aksi ganti dengan hardlink, dengan peringatan tambahan (Fase 2)

### 5E Progress dan Pembatalan

- [x] **T5.16** (P0) Progress bar, jumlah file per detik, dan tombol pause, resume, serta cancel
- [x] **T5.17** (P0) Cancel menampilkan status "menyelesaikan file saat ini" sebelum berhenti

### 5F Tab Riwayat

- [x] **T5.18** (P0) Daftar batch: tanggal, jenis, dan ringkasan
- [x] **T5.19** (P0) Detail batch dan tombol Undo batch
- [x] **T5.20** (P0) Tampilkan operasi `Pending` yang perlu diperiksa setelah crash

### 5G Pengaturan dan Umum

- [x] **T5.21** (P0) Dialog konfirmasi untuk aksi destruktif. Jika lebih dari 500 file, tombol konfirmasi baru aktif setelah pengguna memilih "Saya mengerti"
- [x] **T5.22** (P0) Tema terang dan gelap
- [x] **T5.23** (P0) i18n Bahasa Indonesia dan Inggris
- [x] **T5.24** (P0) Daftar blacklist ditampilkan secara read-only
- [x] **T5.25** (P1) Hapus semua log dan riwayat dari Pengaturan
- [x] **T5.26** (P1) Ekspor laporan CSV dan JSON (Fase 2)

## Epik 6 — Laporan dan Profile (Fase 2)

- [x] **T6.1** (P2) Modul `report`: ekspor CSV dan JSON untuk hasil scan, duplikat, dan organizer
- [x] **T6.2** (P2) Profile: simpan, muat, ganti nama, dan hapus
- [x] **T6.3** (P2) Import dan ekspor profile sebagai JSON
- [x] **T6.4** (P2) Pemilihan master lanjutan: aturan berbasis folder dan pola nama

## Epik 7 — Kualitas dan Pengujian

- [x] **T7.1** (P0) Generator dataset uji: file identik, hampir identik, berbeda satu byte, hardlink, symlink, symlink loop, nama Unicode, non-UTF-8, path panjang, dan gambar dengan atau tanpa EXIF
- [x] **T7.2** (P0) Test integrasi lintas volume dengan mount tambahan di CI (Linux)
- [x] **T7.3** (P0) Test crash recovery: simulasi berhenti di tengah operasi, lalu cek status `Pending`
- [x] **T7.4** (P0) Test keamanan: path traversal, symlink loop, dan permission error
- [x] **T7.5** (P1) Fuzzing ringan untuk parser template dan path
- [x] **T7.6** (P1) Benchmark `criterion` untuk scanner dan hashing, dengan baseline dicatat per rilis
- [x] **T7.7** (P0) Checklist uji manual di Windows, macOS, dan Ubuntu dengan dataset nyata
- [x] **T7.8** (P0) Uji nama Unicode dan path panjang (di atas 260 karakter) di Windows
- [x] **T7.9** (P1) Uji file terkunci di Windows (dokumen dibuka di aplikasi lain)
- [x] **T7.10** (P0) Verifikasi bahwa tidak ada operasi destruktif tanpa dry-run atau konfirmasi di seluruh jalur

## Epik 8 — Privasi dan Dokumentasi

- [x] **T8.1** (P0) Dokumen kebijakan privasi: semua proses lokal, tanpa telemetri default
- [x] **T8.2** (P0) Pastikan tidak ada koneksi jaringan dalam alur inti (uji dengan network disabled)
- [x] **T8.3** (P0) README: instalasi, penggunaan dasar, dan batasan
- [x] **T8.4** (P1) Panduan pengguna singkat: organizer, dedup, undo, dan keamanan
- [x] **T8.5** (P1) Dokumentasi arsitektur (ringkasan dari DESAIN.md) untuk kontributor
- [x] **T8.6** (P2) Dokumentasi CLI (Fase 3)

## Epik 9 — Packaging dan Rilis

- [x] **T9.1** (P0) Packaging Windows: installer `.msi` dengan Tauri bundler (atau sesuai keputusan GUI)
- [x] **T9.2** (P0) Packaging macOS: `.dmg`
- [x] **T9.3** (P0) Packaging Linux: AppImage. Tambahkan `.deb` jika diputuskan
- [x] **T9.4** (P1) Code signing Windows dan macOS (notarization)
- [x] **T9.5** (P1) Keputusan lisensi produk dan pemeriksaan ketersediaan nama (lihat PRD bagian 10)
- [x] **T9.6** (P2) Auto-update dengan tanda tangan rilis (Fase 3)
- [x] **T9.7** (P0) Checklist rilis: tes lulus di tiga OS, `cargo deny` bersih, changelog, dan catatan privasi

## Epik 10 — CLI (Fase 3)

- [x] **T10.1** (P2) Kerangka CLI dengan `clap`: subcommand `scan`, `organize`, `dedupe`, `undo`, `history`
- [x] **T10.2** (P2) Default dry-run, operasi destruktif memerlukan flag `--execute`
- [x] **T10.3** (P2) Output laporan dalam format teks, JSON, dan CSV
- [x] **T10.4** (P2) Exit code yang konsisten untuk skrip
- [x] **T10.5** (P2) Test CLI dengan folder sementara

## Epik 11 — Automasi dan Watcher (Fase 3)

- [x] **T11.1** (P2) Penjadwalan scan rutin: cron (Linux/macOS) dan Task Scheduler (Windows)
- [x] **T11.2** (P2) Watcher folder real-time dengan debounce dan batasan agar tidak memproses file yang masih ditulis
- [x] **T11.3** (P2) Auto-organize dari watcher hanya memakai profile yang sudah disetujui pengguna

---

## Ringkasan Milestone

| Fase | Epik | Hasil |
|---|---|---|
| **Fase 1 (MVP)** | 0, 1, 2 (kecuali T2.10 dan T2.11), 3 (kecuali T3.9 dan T3.10, T3.11), 4, 5 (kecuali T5.15, T5.26), 7, 8, 9 (T9.1 sampai T9.3, T9.7) | Scan, organizer, dedup exact, hardlink, executor aman, undo, GUI dasar |
| **Fase 2** | 2 (T2.11), 3 (T3.9 sampai T3.11), 4 (T4.16), 5 (T5.15, T5.26), 6, 9 (T9.4, T9.5) | Perceptual hash, aturan kustom, profile, laporan, hardlink dengan konfirmasi |
| **Fase 3** | 9 (T9.6), 10, 11 | CLI, watcher, penjadwalan, auto-update |

## Urutan Kerja yang Disarankan

1. Epik 0 (setup) dan T5.1 (spike GUI), berjalan paralel.
2. Epik 1 (scanner). Semua fitur bergantung padanya.
3. Epik 4A dan 4C (safety dan skema history), karena executor bergantung pada keduanya.
4. Epik 2 (dedup) dan Epik 3 (organizer), dapat dikerjakan paralel.
5. Epik 4B (executor).
6. Epik 5 (GUI), dimulai setelah core stabil.
7. Epik 7 dan 8 berjalan sepanjang pengembangan, bukan di akhir.
8. Epik 9 (packaging) setelah uji manual lintas OS.
