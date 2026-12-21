use image::imageops::FilterType;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

const SKY_FILES: [&str; 6] = [
    "sky512_bk.tex",
    "sky512_dn.tex",
    "sky512_ft.tex",
    "sky512_lf.tex",
    "sky512_rt.tex",
    "sky512_up.tex",
];

fn backup_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|e| e.to_string())?
        .join("sky_backup");
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create sky backup folder: {e}"))?;
    Ok(dir)
}

/// Finds all Roblox `PlatformContent\pc\textures\sky` directories (standard Versions + Bloxstrap/Fishstrap).
pub fn find_roblox_sky_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") else {
        return dirs;
    };
    let base = PathBuf::from(local_app_data);

    // Standard Roblox installation: %LOCALAPPDATA%\Roblox\Versions\version-*\PlatformContent\pc\textures\sky
    let versions_dir = base.join("Roblox").join("Versions");
    if let Ok(entries) = fs::read_dir(&versions_dir) {
        for entry in entries.flatten() {
            let sky_dir = entry
                .path()
                .join("PlatformContent")
                .join("pc")
                .join("textures")
                .join("sky");
            if sky_dir.is_dir() {
                dirs.push(sky_dir);
            }
        }
    }

    // Bloxstrap / Fishstrap custom modifications folder
    for strap in ["Bloxstrap", "Fishstrap"] {
        let strap_root = base.join(strap);
        if strap_root.is_dir() {
            let mod_sky = strap_root
                .join("Modifications")
                .join("PlatformContent")
                .join("pc")
                .join("textures")
                .join("sky");
            if mod_sky.is_dir() || fs::create_dir_all(&mod_sky).is_ok() {
                dirs.push(mod_sky);
            }
        }
    }

    dirs
}

/// Encodes an RGBA8 image into an uncompressed 32-bit BGRA DDS file (compatible with Roblox `.tex`).
pub fn rgba_to_dds(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let expected = (width as usize) * (height as usize) * 4;
    let mut out = Vec::with_capacity(128 + expected);

    // Magic "DDS "
    out.extend_from_slice(b"DDS ");

    let mut hdr = [0u32; 31];
    hdr[0] = 124; // dwSize
    // DDSD_CAPS (0x1) | DDSD_HEIGHT (0x2) | DDSD_WIDTH (0x4) | DDSD_PITCH (0x8) | DDSD_PIXELFORMAT (0x1000)
    hdr[1] = 0x0000_100F;
    hdr[2] = height;
    hdr[3] = width;
    hdr[4] = width * 4; // dwPitchOrLinearSize
    // DDS_PIXELFORMAT at offset 18 (72 bytes into DDS_HEADER)
    hdr[18] = 32; // ddspf.dwSize
    hdr[19] = 0x0000_0041; // DDPF_RGB (0x40) | DDPF_ALPHAPIXELS (0x1)
    hdr[21] = 32; // dwRGBBitCount
    hdr[22] = 0x00FF_0000; // R mask (BGRA little-endian)
    hdr[23] = 0x0000_FF00; // G mask
    hdr[24] = 0x0000_00FF; // B mask
    hdr[25] = 0xFF00_0000; // A mask
    hdr[26] = 0x0000_1000; // DDSCAPS_TEXTURE

    for word in hdr {
        out.extend_from_slice(&word.to_le_bytes());
    }

    for px in rgba.chunks_exact(4).take((width as usize) * (height as usize)) {
        out.push(px[2]); // B
        out.push(px[1]); // G
        out.push(px[0]); // R
        out.push(px[3]); // A
    }
    out
}

fn ensure_backup(sky_dir: &Path, backup: &Path) {
    for name in SKY_FILES {
        let bak_file = backup.join(name);
        if !bak_file.exists() {
            let src = sky_dir.join(name);
            if src.is_file() {
                let _ = fs::copy(&src, &bak_file);
            }
        }
    }
}

pub fn apply_sky_bytes(app: &AppHandle, raw_bytes: &[u8]) -> Result<String, String> {
    let sky_dirs = find_roblox_sky_dirs();
    if sky_dirs.is_empty() {
        return Err("Roblox sky folder not found under %LOCALAPPDATA%\\Roblox\\Versions.".into());
    }

    let dds_bytes = if raw_bytes.starts_with(b"DDS ") {
        raw_bytes.to_vec()
    } else {
        let img = image::load_from_memory(raw_bytes)
            .map_err(|e| format!("Could not decode sky image: {e}"))?;
        let resized = img.resize_exact(512, 512, FilterType::Lanczos3).to_rgba8();
        rgba_to_dds(512, 512, resized.as_raw())
    };

    let bak = backup_dir(app)?;
    let mut updated_dirs = 0usize;
    for dir in &sky_dirs {
        ensure_backup(dir, &bak);
        let mut ok_all = true;
        for name in SKY_FILES {
            if fs::write(dir.join(name), &dds_bytes).is_err() {
                ok_all = false;
            }
        }
        if ok_all {
            updated_dirs += 1;
        }
    }

    if updated_dirs == 0 {
        return Err("Failed to write skybox .tex files (check folder permissions).".into());
    }

    Ok(format!("Applied custom sky to {updated_dirs} Roblox folder(s)."))
}

pub async fn apply_sky_asset_id(app: &AppHandle, asset_id: &str) -> Result<String, String> {
    let clean_id: String = asset_id.chars().filter(|c| c.is_ascii_digit()).collect();
    if clean_id.is_empty() {
        return Err("Enter a valid numeric Roblox Asset ID.".into());
    }

    let client = reqwest::Client::builder()
        .user_agent("Roblox/WinInet")
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let url = format!("https://assetdelivery.roblox.com/v1/asset/?id={clean_id}");
    let bytes = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch asset {clean_id}: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Asset {clean_id} download failed: {e}"))?
        .bytes()
        .await
        .map_err(|e| format!("Could not read asset {clean_id}: {e}"))?;

    // If the asset is a Roblox Decal XML, extract the underlying image asset ID and fetch it.
    if bytes.starts_with(b"<roblox") {
        let text = String::from_utf8_lossy(&bytes);
        let re = regex::Regex::new(r"id=(\d+)").map_err(|e| e.to_string())?;
        if let Some(cap) = re.captures(&text).and_then(|c| c.get(1)) {
            let inner_id = cap.as_str();
            let inner_url = format!("https://assetdelivery.roblox.com/v1/asset/?id={inner_id}");
            let inner_bytes = client
                .get(&inner_url)
                .send()
                .await
                .map_err(|e| format!("Failed to fetch decal image {inner_id}: {e}"))?
                .error_for_status()
                .map_err(|e| format!("Decal image {inner_id} download failed: {e}"))?
                .bytes()
                .await
                .map_err(|e| format!("Could not read decal image {inner_id}: {e}"))?;
            return apply_sky_bytes(app, &inner_bytes);
        }
        return Err("Asset is a Roblox XML model without an image ID.".into());
    }

    apply_sky_bytes(app, &bytes)
}

pub fn restore_sky(app: &AppHandle) -> Result<String, String> {
    let bak = backup_dir(app)?;
    let sky_dirs = find_roblox_sky_dirs();
    if sky_dirs.is_empty() {
        return Err("Roblox sky folder not found.".into());
    }

    let mut restored = 0usize;
    for dir in &sky_dirs {
        for name in SKY_FILES {
            let bak_file = bak.join(name);
            if bak_file.is_file() {
                if fs::copy(&bak_file, dir.join(name)).is_ok() {
                    restored += 1;
                }
            }
        }
    }

    if restored == 0 {
        return Ok("No backed-up skybox files found to restore.".into());
    }
    Ok(format!("Restored {restored} original skybox texture file(s)."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dds_header_and_bgra_layout_are_valid() {
        let rgba = [255u8, 10, 20, 255, 0, 128, 64, 200];
        let dds = rgba_to_dds(2, 1, &rgba);
        assert_eq!(dds.len(), 128 + 8);
        assert_eq!(&dds[0..4], b"DDS ");
        // Pixel 0: RGBA(255, 10, 20, 255) -> BGRA(20, 10, 255, 255)
        assert_eq!(&dds[128..132], &[20, 10, 255, 255]);
    }
}
