# Checklist Rilis — Smart File Organizer & Duplicate Finder (T9.7)

Pastikan seluruh item di bawah terverifikasi sebelum menerbitkan tag rilis `v*` publik:

## 1. Kualitas Kode & Pengujian Lintas OS
- [ ] Seluruh job CI lulus di **Windows**, **macOS**, dan **Ubuntu** (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`).
- [ ] Uji lintas volume di CI Linux (`SFO_CROSS_VOLUME_DIR_A` / `SFO_CROSS_VOLUME_DIR_B`) lulus tanpa residu `.sfo-tmp`.
- [ ] Uji offline (`cargo test -p sfo-core --offline`) dan test privasi (`privacy_and_offline`) lulus.
- [ ] Checklist uji manual ([MANUAL-TEST-CHECKLIST.md](MANUAL-TEST-CHECKLIST.md)) selesai dijalankan pada dataset nyata di Windows, macOS, dan Ubuntu.

## 2. Keamanan Dependensi & Privasi
- [ ] `cargo deny check` lulus bersih (advisories, lisensi sesuai [deny.toml](../deny.toml), bans, sources).
- [ ] `cargo audit` tidak melaporkan kerentanan kritis/tinggi tanpa mitigasi.
- [ ] [PRIVACY.md](PRIVACY.md) mutakhir dan sesuai perilaku aktual biner rilis (nol koneksi jaringan alur inti, nol telemetri default).

## 3. Dokumentasi & Legal
- [ ] [CHANGELOG.md](../CHANGELOG.md) diperbarui dengan nomor versi dan tanggal rilis.
- [ ] Versi di [Cargo.toml](../Cargo.toml) dan [tauri.conf.json](../crates/sfo-app/tauri.conf.json) sinkron.
- [ ] Lisensi (`MIT OR Apache-2.0`) dan nama produk final telah diverifikasi sesuai [LICENSING-AND-NAMING.md](LICENSING-AND-NAMING.md).
- [ ] Baseline benchmark ([BENCHMARKS.md](BENCHMARKS.md)) dicatat untuk versi rilis ini.

## 4. Packaging & Penandatanganan Installer
- [ ] Installer Windows (`.msi`) terpasang, terbuka, dan ter-uninstall dengan bersih.
- [ ] Installer macOS (`.dmg`) ditandatangani & lolos notarization Gatekeeper (T9.4).
- [ ] Paket Linux (`AppImage` dan `.deb`) berjalan di Ubuntu 22.04+.
