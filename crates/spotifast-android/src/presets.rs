//! MilkDrop preset pack listing and downloading for Android TV.
//!
//! Reuses `spotifast::milkdrop::{PACKS, list_presets, unpack_presets}` and
//! downloads zip archives to a temp file with size/entry caps so low-memory
//! TV devices stay responsive.

use std::io::Write;
use std::path::{Path, PathBuf};

use spotifast::milkdrop::{PACKS, list_presets, unpack_presets};

const MAX_PACK_BYTES: u64 = 64 * 1024 * 1024; // 64 MiB hard cap

/// Returns the list of installed `.milk` preset paths under `folder`.
pub fn list_installed_presets(folder: &Path) -> Vec<PathBuf> {
    list_presets(folder)
}

/// Returns human-readable metadata for Spotifast's built-in preset packs.
pub fn pack_descriptions() -> Vec<serde_json::Value> {
    PACKS
        .iter()
        .enumerate()
        .map(|(i, p)| {
            serde_json::json!({
                "index": i,
                "name": p.name,
                "url": p.url,
                "note": p.note,
            })
        })
        .collect()
}

/// Downloads preset pack `pack_index` into `folder`, returning how many `.milk`
/// files were unpacked.
pub fn download_pack(pack_index: usize, folder: &Path) -> Result<usize, String> {
    let pack = PACKS
        .get(pack_index)
        .ok_or_else(|| format!("unknown preset pack index: {pack_index}"))?;

    std::fs::create_dir_all(folder).map_err(|e| format!("create presets dir: {e}"))?;

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("tokio runtime: {e}"))?;

    let tmp_path = folder.join(format!(".pack-{pack_index}.zip.tmp"));
    let download_result: Result<Vec<u8>, String> = rt.block_on(async {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(300))
            .build()
            .map_err(|e| format!("reqwest client: {e}"))?;

        let mut resp = client
            .get(pack.url)
            .send()
            .await
            .map_err(|e| format!("{}: {e}", pack.name))?
            .error_for_status()
            .map_err(|e| format!("{}: {e}", pack.name))?;

        let mut file = std::fs::File::create(&tmp_path).map_err(|e| format!("temp file: {e}"))?;
        let mut total = 0u64;
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("download chunk: {e}"))?
        {
            total = total.saturating_add(chunk.len() as u64);
            if total > MAX_PACK_BYTES {
                return Err(format!("{}: archive exceeds 64 MiB limit", pack.name));
            }
            file.write_all(&chunk)
                .map_err(|e| format!("write temp file: {e}"))?;
        }
        file.flush().map_err(|e| format!("flush temp file: {e}"))?;
        drop(file);

        std::fs::read(&tmp_path).map_err(|e| format!("read temp file: {e}"))
    });

    let _ = std::fs::remove_file(&tmp_path);
    let zip_bytes = download_result?;
    unpack_presets(&zip_bytes, folder)
}
