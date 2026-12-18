# PRD — Smart File Organizer & Duplicate Finder

Versi: 1.1
Tanggal: 18 Desember 2026
Status: Draft untuk review

---

## 1. Ringkasan

Smart File Organizer & Duplicate Finder (selanjutnya "SFO") adalah aplikasi desktop lintas platform (Windows, macOS, Linux) yang dibangun dengan Rust. Aplikasi ini membantu pengguna merapikan file dengan dua fitur utama:

1. **Organizer**: merapikan file secara otomatis berdasarkan aturan (jenis, tanggal, pola nama).
2. **Duplicate Finder**: menemukan dan membersihkan file duplikat secara cepat dan aman.

Seluruh proses berjalan lokal. Aplikasi tidak memerlukan koneksi internet dan tidak mengirim data pengguna ke mana pun.

## 2. Tujuan

- Mengurangi waktu pengguna untuk merapikan folder secara manual.
- Mendeteksi duplikat dengan akurat (nol false positive pada dataset uji) dan tetap cepat untuk folder berukuran besar (ratusan GB, ratusan ribu file).
- Memberikan rasa aman: tidak ada penghapusan permanen tanpa konfirmasi eksplisit, dan penghapusan default ke Recycle Bin/Trash.
- Memastikan setiap operasi dapat diaudit dan dibatalkan (undo).

## 3. Target Pengguna

| Persona | Kebutuhan utama |
|---|---|
| Pengguna umum | Folder Download, Desktop, dan Foto yang berantakan |
| Fotografer dan kreator | Banyak file media, butuh pengurutan berdasarkan tanggal EXIF dan deteksi duplikat |
| Developer dan power user | Membersihkan disk, butuh CLI dan automasi (Fase 3) |

## 4. Istilah

- **Master**: file yang dipertahankan dalam satu grup duplikat.
- **Dry-run**: simulasi operasi yang menghasilkan rencana tanpa mengubah file apa pun.
- **Profile**: kumpulan aturan organizer yang disimpan dan bisa dipakai ulang.
- **Hardlink**: dua entri direktori yang menunjuk ke inode/file ID yang sama. Tidak menambah pemakaian ruang.
- **Riwayat (history)**: catatan operasi yang tersimpan di SQLite dan dipakai untuk undo.

## 5. Fitur

### 5.1 Pemindaian (Scan)

- Pengguna dapat memilih satu atau beberapa folder sumber.
- Opsi: sertakan atau kecualikan sub-folder, filter ekstensi, filter ukuran minimum, serta pola pengecualian bergaya `.gitignore`.
- **Batas ukuran minimum default**: file di bawah 1 MB diabaikan secara default (dapat diubah pengguna, termasuk menjadi 1 KB atau 0).
- Scan berjalan multi-thread dan dapat di-pause maupun dibatalkan.
- Progress menampilkan jumlah file, total ukuran, dan kecepatan (file per detik).
- Scan memberi peringatan jika path berada di jaringan (NAS/SMB/NFS) atau drive eksternal (USB), karena koneksi dapat lambat atau terputus di tengah proses. Scan dapat dilanjutkan atau dihentikan oleh pengguna saat itu juga.

### 5.2 Organizer (Aturan Otomatis)

- **Berdasarkan jenis file**: Dokumen, Gambar, Video, Audio, Arsip, Kode, Aplikasi, dan Lainnya. Kategori dan pemetaan ekstensi dapat dikustomisasi.
- **Berdasarkan tanggal**: format `YYYY/MM` atau `YYYY/MM/DD`. Sumber tanggal dapat dipilih: modifikasi, pembuatan, atau EXIF (untuk gambar).
- **Berdasarkan pola nama**: template seperti `{year}/{ext}/{name}`, dan (Fase 2) regex sederhana.
- **Preview wajib** sebelum eksekusi: tabel "dari → ke" yang dapat dicentang atau dilewati per baris.
- **Penanganan konflik nama**: jika nama tujuan sudah ada, sistem menambahkan sufiks `_1`, `_2`, dan seterusnya. File tidak pernah ditimpa diam-diam.
- **Undo**: setiap operasi dicatat sehingga dapat dibatalkan.
- **Profile**: aturan dapat disimpan dan dipakai ulang (Fase 2).

### 5.3 Duplicate Finder

- Algoritma bertingkat untuk efisiensi:
  1. Kelompokkan berdasarkan ukuran file (membuang sebagian besar kandidat dengan cepat).
  2. Hash parsial (4 KB awal dan 4 KB akhir) untuk menyaring lagi.
  3. Hash penuh dengan BLAKE3 (SHA-256 sebagai opsi untuk kebutuhan verifikasi tertentu).
- **Deteksi hardlink**: file yang sudah berbagi inode/file ID (Unix: `dev` + `ino`; Windows: volume serial + file index) tidak dihitung sebagai duplikat, karena tidak menambah pemakaian ruang. Hardlink ditandai secara terpisah di laporan.
- Opsi pencocokan: konten saja, atau nama + konten.
- **Pemilihan master** dapat dikonfigurasi, dengan urutan prioritas:
  1. File berada di folder prioritas yang ditentukan pengguna.
  2. File tertua (berdasarkan waktu pembuatan atau modifikasi).
  3. Nama paling bersih (tanpa pola seperti `(1)`, `- copy`, `_copy`).
- Untuk gambar (Fase 2): perceptual hash (pHash) untuk mendeteksi gambar mirip, misalnya hasil resize atau kompresi berbeda.
- Hasil ditampilkan dalam grup dengan total ruang yang dapat dibebaskan.
- Aksi yang tersedia: pindahkan ke Trash, pindahkan ke folder lain, atau ganti dengan hardlink/symlink (dengan peringatan tambahan).

### 5.4 Keamanan dan Keandalan

- **Dry-run** wajib tersedia untuk semua operasi destruktif.
- Tidak ada penghapusan permanen tanpa konfirmasi eksplisit.
- **Blacklist folder sistem** yang tidak boleh disentuh, misalnya `C:\Windows`, `C:\Program Files`, `/System`, `/usr`, `/bin`, `/etc`.
- **Symlink** secara default tidak diikuti untuk mencegah loop dan pemrosesan di luar folder yang dipilih.
- File terkunci atau izin ditolak: dilewati, dicatat di laporan, dan tidak membuat aplikasi crash.
- **Verifikasi lintas volume**: karena `rename` gagal lintas drive, sistem melakukan copy, verifikasi hash, baru kemudian menghapus sumber. Sumber tidak dihapus sebelum hash tujuan cocok.
- **Strategi file terkunci (Windows)**: jika rename gagal karena lock, sistem melakukan retry dengan jeda singkat (maksimal 3 kali), lalu melewati file tersebut.
- **Atribut yang dipertahankan** saat move/copy: mtime, permission (Unix), dan jika memungkinkan ACL dan xattr. Atribut yang tidak didukung platform dicatat sebagai peringatan.
- Riwayat operasi disimpan lokal (SQLite) untuk audit dan undo.
- Pemeriksaan keamanan input: uji path traversal, nama file non-UTF-8, dan symlink attack, terutama untuk mode CLI.

### 5.5 Antarmuka Pengguna

- GUI dengan empat tab utama: **Organizer**, **Duplicates**, **Riwayat**, dan **Pengaturan**.
- Tema terang dan gelap.
- Bahasa Indonesia dan Inggris.
- Dialog konfirmasi untuk setiap aksi destruktif.
- Ekspor laporan ke CSV dan JSON (Fase 2).

### 5.6 Fitur Tambahan (Fase 3)

- Mode CLI, misalnya `sfo scan ~/Downloads --dedupe`, untuk automasi.
- Penjadwalan scan rutin (cron di Linux/macOS, Task Scheduler di Windows).
- Pemantauan folder real-time (watcher) untuk auto-organize.
- Auto-update aplikasi (Tauri updater), dengan tanda tangan rilis.

## 6. Persyaratan Non-Fungsional

| Aspek | Target |
|---|---|
| Performa scan | 100.000 file dalam kurang dari 2 menit pada SSD (tahap ukuran, tanpa hash) |
| Performa dedup | Target throughput hash diukur dengan benchmark `criterion` dan dicatat di setiap rilis |
| Memori | Kurang dari 300 MB untuk 100.000 file |
| Privasi | Tidak ada koneksi jaringan wajib, tidak ada telemetri default, data tetap lokal |
| Stabilitas | Tidak crash pada path non-UTF-8, nama panjang, atau permission error |
| Lintas platform | Windows 10 ke atas, macOS 12 ke atas, Ubuntu 22.04 ke atas |
| Lisensi | Lisensi produk ditentukan pada tahap awal. Dependensi diperiksa dengan `cargo deny` |

## 7. Di Luar Lingkup Rilis 1.0

- Sinkronisasi cloud.
- Pengenalan wajah atau fitur AI yang kompleks.
- Pemulihan file yang sudah dihapus permanen (data recovery).
- Pengeditan isi file.

## 8. Kebijakan Privasi

Aplikasi menyentuh file pribadi pengguna, sehingga:

- Semua pemrosesan dilakukan secara lokal.
- Tidak ada telemetri aktif secara default. Jika kelak ditambahkan, bersifat opt-in dan dijelaskan secara terbuka.
- Log hanya disimpan di perangkat pengguna dan dapat dihapus kapan saja.
- Dokumen kebijakan privasi lengkap disediakan sebelum rilis publik.

## 9. Metrik Keberhasilan

- Akurasi deteksi duplikat: nol false positive pada dataset uji resmi.
- Waktu scan sesuai target non-fungsional.
- Tingkat crash di bawah 0,1 persen per sesi.
- Tidak ada kasus kehilangan data pada uji integrasi lintas volume.

## 10. Keputusan Terbuka

| # | Pertanyaan | Batas waktu keputusan |
|---|---|---|
| 1 | GUI: Tauri 2 atau Slint | Setelah spike 1–2 hari, sebelum Epik 5 |
| 2 | Lisensi produk: MIT atau Apache-2.0, atau proprietary | Sebelum rilis publik pertama |
| 3 | Nama produk final dan pemeriksaan ketersediaan nama | Sebelum rilis publik pertama |
| 4 | Dukungan Linux: AppImage saja, atau juga .deb | Fase 3 |

## 11. Milestone

- **Fase 1 (MVP)**: scan, organizer berdasarkan jenis dan tanggal, duplicate finder (exact match), deteksi hardlink, executor aman, undo, GUI dasar.
- **Fase 2**: aturan kustom dan regex, profile, perceptual hash gambar, ekspor laporan, pilihan master lanjutan.
- **Fase 3**: CLI, watcher, penjadwalan, auto-update, rilis installer.
