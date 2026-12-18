# Dokumentasi CLI (`sfo`) — T8.6 & Epik 10

Binary `sfo` (`crates/sfo-cli`) memungkinkan pengguna dan skrip otomasi menjalankan fitur inti SFO secara lokal dari terminal.

## Prinsip Keamanan CLI

- **Default Dry-run**: subcommand `organize`, `dedupe --trash`, `undo`, dan `history --clear` **tidak mengubah berkas** tanpa flag `--execute`.
- **Konfirmasi Batch Besar**: eksekusi yang menyentuh `> 500` berkas ditolak (exit code `3`) kecuali flag `--ack-large` disertakan secara eksplisit.
- **Output Bersih**: gunakan `--format json` atau `--format csv` untuk parsing skrip; log diagnostik tidak mencemari stdout.

## Opsi Global

- `--db-dir <DIR>`: direktori database riwayat (`sfo_history.db`) dan cache hash (`sfo_hash_cache.db`).
- `--format <text|json|csv>`: format keluaran laporan (default: `text`).

## Subcommand

### 1. `sfo scan`
```bash
sfo scan ~/Downloads --min-size 1MB --exclude node_modules --exclude .git
sfo scan ~/Downloads --dedupe --format json
```
Opsi penting: `--min-size` (`1MB`, `1KB`, `0`), `-e`/`--exclude`, `--ext`, `--no-subfolders`, `--follow-symlinks`, `--dedupe`, `--match-mode <content|name-and-content>`, `--priority <DIR>`.

### 2. `sfo organize`
```bash
# Dry-run (default)
sfo organize ~/Downloads --target ~/Sorted --min-size 0

# Eksekusi nyata
sfo organize ~/Downloads --target ~/Sorted --date-format ymd --execute
```
Opsi penting: `--target <DIR>`, `--no-category`, `--no-date`, `--date-source <mtime|created>`, `--date-format <ym|ymd>`, `--template <STR>`, `--profile <NAME>`, `--execute`, `--ack-large`.

### 3. `sfo dedupe`
```bash
# Cari duplikat saja (read-only)
sfo dedupe ~/Pictures ~/Downloads --priority ~/Pictures --format csv

# Pindahkan salinan duplikat ke Recycle Bin / Trash
sfo dedupe ~/Pictures ~/Downloads --priority ~/Pictures --trash --execute
```
Opsi penting: `--match-mode`, `--priority`, `--deprioritize`, `--prefer-name`, `--avoid-name`, `--use-created-time`, `--trash`, `--execute`, `--ack-large`.

### 4. `sfo undo`
```bash
sfo undo 12             # Dry-run preview operasi yang akan dibatalkan
sfo undo 12 --execute   # Jalankan undo batch #12
```

### 5. `sfo history`
```bash
sfo history --format json     # Daftar batch
sfo history --batch 12        # Detail operasi batch #12
sfo history --pending         # Periksa operasi Pending (crash recovery)
sfo history --clear --execute # Hapus seluruh riwayat
```

### 6. `sfo schedule`
```bash
# Dry-run konfigurasi jadwal (cron / Windows Task Scheduler)
sfo schedule install --name daily-downloads --roots ~/Downloads --cadence daily --time 09:00 --dedupe

# Pasang ke OS scheduler
sfo schedule install --name daily-downloads --roots ~/Downloads --cadence daily --time 09:00 --execute
sfo schedule uninstall --name daily-downloads --execute
```

### 7. `sfo watch`
```bash
# Auto-organize wajib memakai profile tersimpan yang disetujui (--approve-profile)
sfo watch ~/Downloads --target ~/Sorted --profile "Foto Studio" --approve-profile
sfo watch ~/Downloads --target ~/Sorted --profile "Foto Studio" --approve-profile --execute
```

## Kode Keluar (Exit Codes)

| Kode | Konstanta | Arti |
|---|---|---|
| `0` | `EXIT_OK` | Berhasil penuh |
| `1` | `EXIT_ERROR` | Kesalahan I/O, Trash, atau database SQLite |
| `2` | `EXIT_PARTIAL_FAILURE` | Sebagian berkas gagal / perlu scan ulang (best-effort) |
| `3` | `EXIT_SAFETY_OR_CONFIRMATION` | Ditolak lapisan safety (blacklist, traversal, ruang disk, atau `> 500` file tanpa `--ack-large`) |
| `4` | `EXIT_INVALID_INPUT` | Argumen atau konfigurasi tidak valid |
