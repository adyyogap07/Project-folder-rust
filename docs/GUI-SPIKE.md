# Keputusan Spike GUI (T5.1): Tauri 2 vs Slint

Tanggal: 18 Desember 2026  
Status: **Diputuskan — Tauri 2**  
Acuan: PRD.md bagian 10 (#1), DESAIN.md bagian 2, 3, 4, 8, dan TASKS.md T5.1

---

## 1. Kriteria Evaluasi

Sesuai **T5.1**, pemilihan framework GUI dinilai berdasarkan tiga kriteria utama dan kesesuaian arsitektur proyek:

1. **Kinerja daftar 100.000 baris** (tabel preview Organizer & daftar grup Duplicates).
2. **Ukuran binary & distribusi lintas OS** (`.msi` Windows, `.dmg` macOS, `AppImage`/`.deb` Linux).
3. **Pengalaman native & pemeliharaan jangka panjang** (dialog folder OS, tema terang/gelap, i18n, aksesibilitas).

## 2. Perbandingan

| Aspek | Tauri 2 | Slint |
|---|---|---|
| **Kinerja daftar 100.000 baris** | Tinggi bila memakai *windowed virtual scrolling* (hanya merender ~30–50 baris DOM yang terlihat + pagination/slice IPC dari `sfo-app` state). | Tinggi secara native melalui `ListView` tervirtualisasi, namun kustomisasi kolom tabel kompleks (checkbox per baris, badge konflik, tooltip alasan skip) lebih terbatas. |
| **Ukuran binary** | ~8–15 MB (memanfaatkan WebView2 bawaan Windows 10/11, WKWebView macOS, WebKitGTK Linux). | ~6–14 MB (tanpa WebView sistem, menyertakan renderer sendiri). |
| **Pengalaman native** | Dialog folder/file native lewat `tauri-plugin-dialog`, window chrome native, dan dukungan aksesibilitas browser (ARIA, keyboard navigation) matang. | Tampilan konsisten di semua OS, tetapi dialog file OS dan integrasi aksesibilitas/IME masih memerlukan perhatian ekstra. |
| **Kesesuaian arsitektur & rilis** | Selaras penuh dengan DESAIN.md (`sfo-app` + command/event bridge), TASKS.md T9.1 (Tauri bundler `.msi`/`.dmg`/AppImage), dan PRD 5.6 (Tauri updater Fase 3). | Membutuhkan bundler eksternal terpisah (`cargo-packager`/WiX) dan mekanisme auto-update terpisah. |
| **Kompleksitas build** | Memakai frontend HTML/CSS/ES module murni tanpa bundler Node (`frontendDist: "ui"`), sehingga tidak menambah dependensi `node_modules` ke repo. | Memakai file `.slint` yang dikompilasi saat build Rust. |

## 3. Keputusan

Memilih **Tauri 2** dengan arsitektur berikut:

1. **Pemisahan Jembatan UI (`AppBridge` + `AppState`)**: seluruh logika pemanggilan `sfo-core`, manajemen state, konfirmasi >500 berkas, pemotongan slice virtual untuk 100.000 baris, dan penerjemahan event `crossbeam-channel` berada di modul Rust murni (`state.rs` dan `bridge.rs`) yang dapat diuji penuh oleh `cargo test` tanpa memerlukan display server.
2. **Command & Event Tauri (`commands.rs`)**: lapisan tipis `#[tauri::command]` dan `AppHandle::emit` yang meneruskan perintah dan event ke frontend.
3. **Frontend Zero-Bundler (`ui/`)**: HTML + CSS + ES modules dengan **virtual table** (hanya merender baris di viewport sehingga daftar 100.000 baris tetap responsif), tanpa ketergantungan npm/bundler eksternal.

## 4. Konsekuensi

- Pada Linux (termasuk runner CI `ubuntu-latest`), build membutuhkan pustaka sistem GTK/WebKitGTK (`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`).
- Jika di masa depan kompleksitas frontend meningkat, folder `ui/` dapat diganti ke Svelte/TypeScript tanpa mengubah `sfo-core` maupun kontrak command/event di `AppBridge`.
