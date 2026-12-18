# Panduan Packaging, Code Signing & Notarization (T9.1–T9.4)

## 1. Perintah Packaging Lokal

Pastikan `tauri-cli` sudah terpasang (`cargo install tauri-cli --version "^2"`):

- **Windows (`.msi`)**:
  ```powershell
  cd crates/sfo-app
  cargo tauri build --bundles msi
  ```
- **macOS (`.dmg` & `.app`)**:
  ```bash
  cd crates/sfo-app
  cargo tauri build --bundles dmg,app
  ```
- **Linux (`AppImage` & `.deb`)**:
  ```bash
  cd crates/sfo-app
  cargo tauri build --bundles appimage,deb
  ```

## 2. Konfigurasi Code Signing (T9.4)

Workflow `.github/workflows/release.yml` berjalan otomatis saat tag `v*` di-push dan membuat draft GitHub Release. Untuk mengaktifkan penandatanganan biner sebelum rilis publik, tambahkan GitHub Repository Secrets berikut:

### Windows (Authenticode `.msi`)
1. Siapkan sertifikat Code Signing EV/OV (`.pfx`) atau Azure Trusted Signing.
2. Pada langkah penandatanganan Windows (`tauri.conf.json` → `bundle.windows.certificateThumbprint` atau `signtool` di CI), atur secret `WINDOWS_CERT_THUMBPRINT` dan impor sertifikat ke store CI sebelum `tauri-action` berjalan.

### macOS (Developer ID + Notarization `.dmg`)
Tambahkan enam secret berikut agar `tauri-bundler` menandatangani dan melakukan notarization Apple otomatis:
- `APPLE_CERTIFICATE`: sertifikat Developer ID Application (`.p12`) yang di-encode Base64.
- `APPLE_CERTIFICATE_PASSWORD`: kata sandi berkas `.p12`.
- `APPLE_SIGNING_IDENTITY`: nama identitas, mis. `Developer ID Application: Nama Anda (TEAMID)`.
- `APPLE_ID`: email Apple Developer.
- `APPLE_PASSWORD`: *app-specific password* Apple ID.
- `APPLE_TEAM_ID`: Team ID 10 karakter dari Apple Developer Portal.

## 3. Penandatanganan Auto-Update (T9.6)

1. Buat pasangan kunci minisign Tauri:
   ```bash
   cargo tauri signer generate -w ~/.tauri/sfo.key
   ```
2. Salin public key ke `plugins.updater.pubkey` di [tauri.conf.json](../crates/sfo-app/tauri.conf.json).
3. Tambahkan secret `TAURI_SIGNING_PRIVATE_KEY` dan `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` di GitHub Secrets agar workflow rilis menghasilkan berkas tanda tangan `.sig` dan `latest.json` secara otomatis.
4. Di aplikasi, pemeriksaan pembaruan bersifat **opt-in manual** (hanya berjalan saat pengguna menekan tombol *Periksa pembaruan* di tab Pengaturan) agar tetap mematuhi kebijakan privasi tanpa koneksi jaringan otomatis.
