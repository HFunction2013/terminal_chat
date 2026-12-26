//! Build-time application icon generator (#214).
//!
//! The repository stores a single transparent PNG master (`docs/images/icon.png`);
//! platform-specific ICO / ICNS files are generated from it during compilation
//! instead of being checked in.

use image::imageops::FilterType;
use image::{ImageFormat, RgbaImage};
use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

const ICO_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

/// ICNS chunk tags/sizes in the same layout produced by Pillow's ICNS writer.
const ICNS_CHUNKS: [(&[u8; 4], u32); 8] = [
    (b"ic07", 128),
    (b"ic08", 256),
    (b"ic09", 512),
    (b"ic10", 1024),
    (b"ic11", 32),
    (b"ic12", 64),
    (b"ic13", 256),
    (b"ic14", 512),
];

fn load_rgba(path: &Path) -> Result<RgbaImage, String> {
    let image = image::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    Ok(image.to_rgba8())
}

fn resized_png(
    master: &RgbaImage,
    size: u32,
    cache: &mut HashMap<u32, Vec<u8>>,
) -> Result<Vec<u8>, String> {
    if let Some(bytes) = cache.get(&size) {
        return Ok(bytes.clone());
    }
    let resized = if master.width() == size && master.height() == size {
        master.clone()
    } else {
        image::imageops::resize(master, size, size, FilterType::Lanczos3)
    };
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(resized)
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .map_err(|e| format!("encode {size}px PNG: {e}"))?;
    cache.insert(size, bytes.clone());
    Ok(bytes)
}

/// Build a multi-size Windows ICO containing PNG-compressed frames.
pub fn build_ico(master: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut cache = HashMap::new();
    let mut frames = Vec::with_capacity(ICO_SIZES.len());
    for size in ICO_SIZES {
        frames.push((size, resized_png(master, size, &mut cache)?));
    }
    let count = frames.len() as u16;
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    let mut offset = 6 + 16 * frames.len();
    for (size, png) in &frames {
        let dim = if *size == 256 { 0 } else { *size as u8 };
        out.push(dim);
        out.push(dim);
        out.push(0);
        out.push(0);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += png.len();
    }
    for (_, png) in frames {
        out.extend_from_slice(&png);
    }
    Ok(out)
}

/// Build a macOS ICNS containing PNG chunks plus the optional TOC entry.
pub fn build_icns(master: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut cache = HashMap::new();
    let mut chunks = Vec::with_capacity(ICNS_CHUNKS.len());
    for (tag, size) in ICNS_CHUNKS {
        chunks.push((tag, resized_png(master, size, &mut cache)?));
    }
    let toc_len = 8 + 8 * chunks.len() as u32;
    let total_len =
        8 + toc_len as usize + chunks.iter().map(|(_, png)| 8 + png.len()).sum::<usize>();
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(b"icns");
    out.extend_from_slice(&(total_len as u32).to_be_bytes());
    out.extend_from_slice(b"TOC ");
    out.extend_from_slice(&toc_len.to_be_bytes());
    for (tag, png) in &chunks {
        out.extend_from_slice(tag.as_slice());
        out.extend_from_slice(&((8 + png.len()) as u32).to_be_bytes());
    }
    for (tag, png) in chunks {
        out.extend_from_slice(tag);
        out.extend_from_slice(&((8 + png.len()) as u32).to_be_bytes());
        out.extend_from_slice(&png);
    }
    Ok(out)
}

/// Generate `icon.ico` and `icon.icns` into `out_dir` from the master PNG.
pub fn generate_all(png_path: &Path, out_dir: &Path) -> Result<(PathBuf, PathBuf), String> {
    let master = load_rgba(png_path)?;
    fs::create_dir_all(out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;
    let ico_path = out_dir.join("icon.ico");
    let icns_path = out_dir.join("icon.icns");
    fs::write(&ico_path, build_ico(&master)?)
        .map_err(|e| format!("write {}: {e}", ico_path.display()))?;
    fs::write(&icns_path, build_icns(&master)?)
        .map_err(|e| format!("write {}: {e}", icns_path.display()))?;
    Ok((ico_path, icns_path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn master_icon() -> RgbaImage {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/images/icon.png");
        load_rgba(&path).expect("load master icon")
    }

    #[test]
    fn generates_multi_size_ico_with_png_frames() {
        let master = master_icon();
        assert_eq!((master.width(), master.height()), (1024, 1024));
        // White background outside the rounded corners is transparent, while
        // the supplied light outer frame and opaque center remain intact.
        assert_eq!(master.get_pixel(0, 0)[3], 0);
        assert_eq!(master.get_pixel(512, 512)[3], 255);
        let frame = master.get_pixel(512, 20);
        assert_eq!(frame[3], 255);
        assert!(frame[0] > 180 && frame[1] > 180 && frame[2] > 180);
        let ico = build_ico(&master).unwrap();
        assert_eq!(&ico[0..4], &[0, 0, 1, 0]);
        assert_eq!(u16::from_le_bytes(ico[4..6].try_into().unwrap()), 7);
        assert_eq!(ico[6], 16);
        assert_eq!(ico[6 + 6 * 16], 0, "last entry encodes 256px as 0");
        let entries: Vec<&[u8]> = (0..7)
            .map(|i| {
                let off = 6 + i * 16;
                let size = u32::from_le_bytes(ico[off + 8..off + 12].try_into().unwrap()) as usize;
                let pos = u32::from_le_bytes(ico[off + 12..off + 16].try_into().unwrap()) as usize;
                &ico[pos..pos + size]
            })
            .collect();
        assert!(entries.iter().all(|png| png.starts_with(b"\x89PNG\r\n\x1a\n")));
    }

    #[test]
    fn generates_valid_icns_container() {
        let master = master_icon();
        let icns = build_icns(&master).unwrap();
        assert_eq!(&icns[0..4], b"icns");
        assert_eq!(u32::from_be_bytes(icns[4..8].try_into().unwrap()) as usize, icns.len());
        assert_eq!(&icns[8..12], b"TOC ");
        let mut pos = 8;
        let mut tags = Vec::new();
        while pos + 8 <= icns.len() {
            let tag = &icns[pos..pos + 4];
            let len = u32::from_be_bytes(icns[pos + 4..pos + 8].try_into().unwrap()) as usize;
            tags.push(String::from_utf8_lossy(tag).into_owned());
            assert!(len >= 8 && pos + len <= icns.len());
            if tag != b"TOC " {
                assert!(icns[pos + 8..pos + 12].starts_with(b"\x89PNG"));
            }
            pos += len;
        }
        assert_eq!(pos, icns.len());
        assert_eq!(tags.len(), 9);
    }

    #[test]
    fn writes_generated_formats_to_output_dir() {
        let base = std::env::temp_dir().join(format!(
            "tc-icon-build-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        let png = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/images/icon.png");
        let (ico, icns) = generate_all(&png, &base).unwrap();
        assert!(fs::read(&ico).unwrap().starts_with(&[0, 0, 1, 0]));
        assert!(fs::read(&icns).unwrap().starts_with(b"icns"));
        let _ = fs::remove_dir_all(&base);
    }
}
