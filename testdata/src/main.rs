//! CLI kecil untuk menghasilkan dataset uji `testdata/` secara manual (T0.8, T7.1, T7.7).

use std::path::PathBuf;

use anyhow::Result;

fn main() -> Result<()> {
    let out_dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("./tmp-sfo-testdata"));

    let ds = sfo_testdata::generate_dataset(&out_dir)?;
    println!(
        "Dataset uji berhasil dibuat di: {}",
        ds.root.to_string_lossy()
    );
    println!("- Grup identik: {} berkas", ds.identical_group.len());
    println!("- Beda satu byte: {} berkas", ds.one_byte_diff_files.len());
    println!(
        "- Symlink dibuat: {}, loop: {}",
        ds.symlink_created, ds.symlink_loop_created
    );
    println!(
        "- Path panjang (>260): {} karakter",
        ds.long_path_file.to_string_lossy().len()
    );
    Ok(())
}
