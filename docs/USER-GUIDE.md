# Panduan Pengguna Singkat — Smart File Organizer

Panduan ini merangkum alur penggunaan **Organizer**, **Duplicate Finder**, **Undo**, dan fitur **Keamanan** di SFO.

---

## 1. Pemindaian Awal (Scan)

1. Klik **Tambah…** untuk memilih satu atau beberapa folder sumber.
2. Pilih batas ukuran minimum (default **1 MB** agar berkas sistem kecil terlewati; ubah ke **1 KB** atau **0 B** bila perlu).
3. Isi **Exclude** (mis. `node_modules, .git`) dan **Filter Ekstensi** (opsional).
4. Jika folder sumber berada di jaringan (`SMB`/`NFS`) atau drive `USB`, dialog peringatan akan muncul. Pilih **Lanjutkan** atau **Batal**.
5. Selama pemindaian berjalan, Anda dapat memakai tombol **⏸ Pause**, **▶ Resume**, atau **✕ Cancel** (menunggu berkas yang sedang diproses selesai agar tetap rapi).

## 2. Merapikan Berkas (Tab Organizer)

1. Pilih aturan pengelompokan:
   - **Jenis**: mengelompokkan ke folder `Dokumen`, `Gambar`, `Video`, `Audio`, `Arsip`, `Kode`, `Aplikasi`, `Lainnya`.
   - **Tanggal**: pilih sumber tanggal (`mtime` atau `created`) dan format (`YYYY/MM` atau `YYYY/MM/DD`).
   - **Template (opsional)**: contoh `{category}/{year}/{ext}/{name}`.
2. Pilih **Folder Tujuan**, lalu klik **Buat Preview**.
3. Periksa tabel preview **dari → ke**:
   - Anda dapat mencentang atau mengosongkan baris tertentu.
   - Indikator `konflik` menandakan berkas akan diberi sufiks `_1`, `_2`, dst. agar berkas yang sudah ada tidak tertimpa.
   - Indikator `dilewati` menandakan berkas sudah berada di lokasi tujuan atau tidak memenuhi syarat.
4. Klik **Dry-run** untuk menguji seluruh validasi keamanan tanpa mengubah berkas apa pun.
5. Klik **Jalankan** untuk memindahkan berkas. Jika jumlah berkas **> 500**, centang **"Saya mengerti"** sebelum tombol konfirmasi aktif.
6. Anda dapat menyimpan kombinasi aturan sebagai **Profile** maupun mengekspor preview ke **CSV / JSON**.

## 3. Membersihkan Duplikat (Tab Duplicates)

1. Pilih mode pencocokan (**Konten saja** atau **Nama + Konten**), isi folder prioritas atau pola nama yang dihindari bila perlu, lalu klik **Cari Duplikat**.
2. Setiap grup menampilkan:
   - **Master** (radio button): berkas yang **dipertahankan**. Anda dapat memilih manual atau memakai **Pilih master otomatis**.
   - **Hardlink** (`hardlink (tidak dihitung)`): berkas yang menunjuk ke data fisik yang sama di disk sehingga tidak ikut dihitung sebagai penghematan ruang dan tidak dicentang untuk dihapus.
   - **Salinan lain**: dicentang ke **Trash** secara default.
3. Klik **Trash yang dicentang** untuk memindahkan salinan terpilih ke Recycle Bin / Trash OS.

## 4. Riwayat & Pembatalan (Tab Riwayat / Undo)

- Setiap eksekusi tercatat sebagai satu **Batch** di SQLite lokal (`sfo_history.db`).
- Klik **Lihat detail** untuk melihat daftar operasi per berkas (status `Done`, `Failed`, `Undone`, `Pending`).
- Klik **Undo batch ini** untuk mengembalikan berkas yang sudah dipindahkan (atau memulihkan dari Trash pada Windows/Linux). Jika di lokasi asal kini sudah ada berkas baru, SFO **membatalkan undo untuk berkas tersebut** agar tidak menimpa data.
- Jika aplikasi pernah berhenti mendadak saat bekerja, SFO mendeteksi operasi berstatus `Pending` saat dibuka kembali dan menampilkan banner peringatan untuk diperiksa.

## 5. Keamanan & Perlindungan Data

- **Blacklist Sistem**: Folder kritis OS (`C:\Windows`, `C:\Program Files`, `/System`, `/usr`, `/etc`, dll.) dilindungi dan ditampilkan secara *read-only* di tab **Pengaturan**.
- **Anti Path Traversal & Sanitasi**: Karakter terlarang OS dan urutan `..` pada template dibersihkan otomatis; panjang komponen dibatasi 255 byte.
- **Pindah Lintas Drive Aman**: Saat memindahkan berkas antar drive/partisi berbeda, SFO menyalin ke berkas sementara `.sfo-tmp`, memverifikasi kecocokan hash **BLAKE3**, menyalin atribut, melakukan `rename`, dan baru menghapus sumber setelah tujuan terverifikasi.
- **Penghapusan Aman**: Penghapusan default selalu masuk ke Recycle Bin / Trash, bukan hapus permanen.
