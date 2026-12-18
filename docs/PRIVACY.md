# Kebijakan Privasi — Smart File Organizer & Duplicate Finder (SFO)

Versi: 1.0  
Tanggal: 18 Desember 2026

## 1. Pemrosesan 100% Lokal

Smart File Organizer & Duplicate Finder ("SFO") memproses seluruh berkas, metadata, indeks hash, dan riwayat operasi **secara lokal di perangkat pengguna**:

- **Tidak ada unggahan data**: isi berkas, nama berkas, struktur folder, dan hasil pemindaian tidak pernah dikirim ke server eksternal mana pun.
- **Tidak ada koneksi jaringan pada alur inti**: modul `sfo-core` (pemindaian, deteksi duplikat, organizer, safety guard, eksekutor, riwayat, laporan, dan profile) bekerja sepenuhnya offline tanpa dependensi klien HTTP/jaringan.

## 2. Tanpa Telemetri Default

- SFO **tidak** mengumpulkan telemetri, analitik penggunaan, pelaporan crash otomatis, atau pengenal perangkat secara default.
- Jika di masa depan fitur opsional seperti pemeriksaan pembaruan (auto-update) ditambahkan pada Fase 3, fitur tersebut hanya bersifat opsional (*opt-in*) dan dijelaskan secara terbuka sebelum diaktifkan.

## 3. Penyimpanan Data Lokal & Logging

Data lokal yang disimpan aplikasi pada direktori data aplikasi OS pengguna meliputi:

1. **Database Riwayat & Profile (`sfo_history.db`)**: menyimpan catatan batch, operasi (`src`/`dst` sebagai BLOB lossless), serta profile aturan organizer untuk mendukung fitur Undo dan pemulihan crash (`Pending`).
2. **Cache Hash (`sfo_hash_cache.db`)**: menyimpan hash parsial/penuh BLAKE3 beserta `size`, `mtime`, dan `file_id` untuk mempercepat pemindaian ulang.
3. **Log Aplikasi (`tracing`)**:
   - Pada tingkat log default (`INFO`), aplikasi hanya mencatat jumlah berkas, ukuran total, dan status operasi, **tidak** mencatat isi berkas dan **tidak** mencatat path direktori lengkap pengguna (path disamarkan dengan `RedactedPath`).
   - Path lengkap hanya dicatat pada tingkat `DEBUG` bila diaktifkan secara eksplisit melalui variabel lingkungan `SFO_LOG=debug`, dan tetap tersimpan secara lokal saja.

## 4. Kendali Penghapusan Data oleh Pengguna

Pengguna dapat menghapus seluruh riwayat batch dan operasi kapan saja melalui tab **Pengaturan → Hapus semua riwayat & log** (memanggil `HistoryStore::clear_history`), maupun menghapus berkas database SQLite di direktori data aplikasi secara langsung.
