# Checklist Uji Manual Lintas Platform (T7.7)

Acuan: DESAIN.md bagian 12 dan TASKS.md T7.7–T7.10.  
Dataset dapat dibuat dengan:

```powershell
cargo run -p sfo-testdata -- ./tmp-sfo-testdata
```

## Matriks Pengujian

Lakukan seluruh skenario di bawah pada **Windows 10/11**, **macOS 12+**, dan **Ubuntu 22.04+**:

### 1. Pemindaian & Filter
- [ ] Pilih 2 folder sumber sekaligus; pastikan kedua folder terpindai.
- [ ] Filter ukuran minimum `1 MB` (default), ubah ke `1 KB` dan `0 B`; pastikan jumlah hasil sesuai.
- [ ] Exclude pattern (`node_modules, .git`); pastikan folder tersebut dilewati.
- [ ] Symlink dan symlink loop tidak diikuti secara default dan tidak menyebabkan crash/hang.
- [ ] Uji pause, resume, dan cancel di tengah scan folder besar; status `"Menyelesaikan file saat ini..."` tampil sebelum berhenti rapi.
- [ ] Uji path jaringan (SMB/NFS) atau USB; dialog peringatan muncul dengan opsi **Lanjutkan** atau **Batal**.

### 2. Organizer & Keamanan
- [ ] Buat preview pada dataset uji; verifikasi tabel virtual tetap responsif, indikator `konflik` dan `dilewati` tampil jelas.
- [ ] Jalankan **Dry-run** terlebih dahulu; verifikasi tidak ada berkas yang berubah di disk dan tidak ada batch baru di Riwayat.
- [ ] Jalankan eksekusi nyata dengan konflik nama; verifikasi sufiks `_1`, `_2` dibuat tanpa menimpa berkas lama.
- [ ] Uji batch `> 500` file; tombol **Konfirmasi & Jalankan** harus tetap nonaktif sebelum mencentang **"Saya mengerti"**.
- [ ] Verifikasi folder sistem di Pengaturan → Blacklist ditampilkan read-only dan tidak dapat dipindai/diubah.

### 3. Duplicate Finder & Hardlink
- [ ] Pada dataset uji: grup identik terdeteksi, sedangkan `near_identical` dan `one_byte_diff` **tidak** terdeteksi sebagai duplikat (0 false positive).
- [ ] Hardlink ditandai `hardlink (tidak dihitung)` dan tidak menambah angka ruang yang dapat dibebaskan.
- [ ] Ubah master manual & jalankan **Pilih master otomatis**; centang Trash menyesuaikan otomatis.
- [ ] Pindahkan duplikat terpilih ke Recycle Bin / Trash dan pastikan berkas benar-benar berada di Trash OS.

### 4. Riwayat, Crash Recovery & Undo
- [ ] Klik **Lihat detail** pada batch di Tab Riwayat dan jalankan **Undo batch ini**; berkas kembali ke lokasi awal.
- [ ] Simulasikan konflik saat undo (letakkan berkas baru di path asal); undo melewatkan berkas tersebut tanpa menimpanya.
- [ ] Uji tema terang/gelap dan i18n `ID`/`EN`.

### 5. Kasus Khusus per OS
- [ ] **Windows**: nama Unicode, path panjang (`> 260` karakter), dan berkas yang sedang dibuka aplikasi lain (terkunci) → retry 3× lalu dilewati rapi.
- [ ] **macOS**: Trash Finder dan case-insensitivity APFS saat deteksi konflik.
- [ ] **Ubuntu**: nama berkas non-UTF-8 dan pemulihan Trash Freedesktop.
