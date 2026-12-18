# Keputusan Lisensi & Pemeriksaan Ketersediaan Nama (T9.5)

Acuan: PRD.md bagian 10 (#2 dan #3) serta TASKS.md T9.5.

## 1. Keputusan Lisensi Produk

Produk ini dirilis dengan lisensi ganda standar ekosistem Rust:

- **`MIT OR Apache-2.0`** ([LICENSE-MIT](../LICENSE-MIT) dan [LICENSE-APACHE](../LICENSE-APACHE)).

### Alasan
1. Selaras penuh dengan dependensi inti di [deny.toml](../deny.toml) (`MIT`, `Apache-2.0`, `BSD`, `ISC`, `MPL-2.0`, `Zlib`).
2. Memudahkan adopsi oleh pengguna individu, fotografer/kreator, maupun kontributor open-source.
3. Memberikan perlindungan paten eksplisit melalui Apache-2.0 sekaligus kesederhanaan MIT.

## 2. Status Penamaan & Pemeriksaan Sebelum Rilis Publik

- **Nama Kerja**: `Smart File Organizer & Duplicate Finder` (`SFO`)
- **Bundle Identifier Tauri**: `id.sfo.app` ([tauri.conf.json](../crates/sfo-app/tauri.conf.json))
- **Nama Crate**: `sfo-core`, `sfo-app`, `sfo-cli`, `sfo-testdata`

Sebelum menerbitkan rilis publik pertama ke crates.io / GitHub Releases / Microsoft Store / Homebrew:
- [ ] Periksa ketersediaan nama paket di `crates.io` (`sfo-core`, `sfo-cli`) jika berniat mempublikasikan crate.
- [ ] Periksa konflik merek dagang/nama aplikasi di repositori target distribusi (GitHub, Flathub, Homebrew Cask, Winget) untuk nama final produk dan identifier `id.sfo.app`.
