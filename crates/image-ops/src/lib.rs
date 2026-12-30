use anyhow::{Context, Result};
use image::{imageops, DynamicImage, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockStyleSample {
    pub bg_rgba: [u8; 4],
    pub fg_rgba: [u8; 4],
    pub is_complex_bg: bool,
}

/// Crop an RGBA image safely within bounds.
pub fn crop_rgba(img: &RgbaImage, rect: Rect) -> Result<RgbaImage> {
    if rect.width == 0 || rect.height == 0 {
        anyhow::bail!("crop rectangle must have positive width and height");
    }
    let x = rect.x.min(img.width().saturating_sub(1));
    let y = rect.y.min(img.height().saturating_sub(1));
    let w = rect.width.min(img.width() - x);
    let h = rect.height.min(img.height() - y);
    Ok(imageops::crop_imm(img, x, y, w, h).to_image())
}

/// Apply pixelation (mosaic) inside `rect` with given `block_size`.
pub fn apply_mosaic(img: &mut RgbaImage, rect: Rect, block_size: u32) {
    let bs = block_size.max(2);
    let x_end = (rect.x + rect.width).min(img.width());
    let y_end = (rect.y + rect.height).min(img.height());

    let mut by = rect.y;
    while by < y_end {
        let mut bx = rect.x;
        while bx < x_end {
            let bw = (bx + bs).min(x_end);
            let bh = (by + bs).min(y_end);
            let mut sum = [0u64; 4];
            let mut count = 0u64;
            for py in by..bh {
                for px in bx..bw {
                    let p = img.get_pixel(px, py).0;
                    for i in 0..4 {
                        sum[i] += p[i] as u64;
                    }
                    count += 1;
                }
            }
            if count > 0 {
                let avg = Rgba([
                    (sum[0] / count) as u8,
                    (sum[1] / count) as u8,
                    (sum[2] / count) as u8,
                    (sum[3] / count) as u8,
                ]);
                for py in by..bh {
                    for px in bx..bw {
                        img.put_pixel(px, py, avg);
                    }
                }
            }
            bx += bs;
        }
        by += bs;
    }
}

/// Sample the 2px perimeter around an OCR text bbox to estimate background color,
/// decide whether the background is visually complex, and pick a high-contrast text color.
pub fn sample_block_style(img: &RgbaImage, rect: Rect) -> BlockStyleSample {
    let mut rs = Vec::new();
    let mut gs = Vec::new();
    let mut bs = Vec::new();

    let pad = 2u32;
    let x0 = rect.x.saturating_sub(pad);
    let y0 = rect.y.saturating_sub(pad);
    let x1 = (rect.x + rect.width + pad).min(img.width().saturating_sub(1));
    let y1 = (rect.y + rect.height + pad).min(img.height().saturating_sub(1));

    for x in x0..=x1 {
        for &y in &[y0, y1] {
            let p = img.get_pixel(x, y).0;
            rs.push(p[0]);
            gs.push(p[1]);
            bs.push(p[2]);
        }
    }
    for y in y0..=y1 {
        for &x in &[x0, x1] {
            let p = img.get_pixel(x, y).0;
            rs.push(p[0]);
            gs.push(p[1]);
            bs.push(p[2]);
        }
    }

    if rs.is_empty() {
        return BlockStyleSample {
            bg_rgba: [255, 255, 255, 235],
            fg_rgba: [20, 20, 20, 255],
            is_complex_bg: false,
        };
    }

    let med_r = median(&mut rs);
    let med_g = median(&mut gs);
    let med_b = median(&mut bs);

    // Compute mean absolute deviation from median to detect complex photo/gradient backgrounds.
    let mad: f32 = rs
        .iter()
        .zip(gs.iter())
        .zip(bs.iter())
        .map(|((&r, &g), &b)| {
            ((r as i32 - med_r as i32).abs()
                + (g as i32 - med_g as i32).abs()
                + (b as i32 - med_b as i32).abs()) as f32
                / 3.0
        })
        .sum::<f32>()
        / rs.len() as f32;

    let is_complex_bg = mad > 24.0;
    let alpha = if is_complex_bg { 225 } else { 255 };

    // Relative luminance (WCAG) to select dark or light foreground text color.
    let luminance = 0.2126 * (med_r as f32) + 0.7152 * (med_g as f32) + 0.0722 * (med_b as f32);
    let fg_rgba = if luminance > 140.0 {
        [18, 18, 20, 255]
    } else {
        [248, 248, 250, 255]
    };

    BlockStyleSample {
        bg_rgba: [med_r, med_g, med_b, alpha],
        fg_rgba,
        is_complex_bg,
    }
}

fn median(values: &mut [u8]) -> u8 {
    values.sort_unstable();
    values[values.len() / 2]
}

/// Decode all QR codes in an RGBA image (cross-platform pure Rust).
pub fn decode_qr_codes(img: &RgbaImage) -> Result<Vec<String>> {
    let gray = DynamicImage::ImageRgba8(img.clone()).to_luma8();
    let mut prepared = rqrr::PreparedImage::prepare(gray);
    let grids = prepared.detect_grids();
    let mut results = Vec::new();
    for grid in grids {
        if let Ok((_meta, content)) = grid.decode() {
            results.push(content);
        }
    }
    Ok(results)
}

/// Encode RGBA image to PNG bytes.
pub fn encode_png(img: &RgbaImage) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    DynamicImage::ImageRgba8(img.clone())
        .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
        .context("failed to encode PNG")?;
    Ok(buf)
}

/// Encode RGBA image to uncompressed top-down 32-bit BGRA BMP bytes with zero intermediate clone.
/// Encodes a 2560x1440 frame in ~3ms instead of hundreds of milliseconds.
pub fn encode_bmp(img: &RgbaImage) -> Result<Vec<u8>> {
    let w = img.width();
    let h = img.height();
    let raw = img.as_raw();
    let pixel_bytes = raw.len();
    let file_size = 54u32.saturating_add(pixel_bytes as u32);
    let mut buf = Vec::with_capacity(54 + pixel_bytes);

    // BITMAPFILEHEADER (14 bytes)
    buf.extend_from_slice(b"BM");
    buf.extend_from_slice(&file_size.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes()); // reserved
    buf.extend_from_slice(&54u32.to_le_bytes()); // pixel data offset

    // BITMAPINFOHEADER (40 bytes) — negative height = top-down row order (zero vertical flip!)
    buf.extend_from_slice(&40u32.to_le_bytes());
    buf.extend_from_slice(&(w as i32).to_le_bytes());
    buf.extend_from_slice(&(-(h as i32)).to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes()); // planes
    buf.extend_from_slice(&32u16.to_le_bytes()); // 32-bit BGRA
    buf.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB (uncompressed)
    buf.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
    buf.extend_from_slice(&0i32.to_le_bytes());
    buf.extend_from_slice(&0i32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());

    // Direct RGBA -> BGRA swizzle into pre-allocated buffer
    for px in raw.chunks_exact(4) {
        buf.push(px[2]);
        buf.push(px[1]);
        buf.push(px[0]);
        buf.push(px[3]);
    }
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_solid_light_background_and_chooses_dark_text() {
        let img = RgbaImage::from_pixel(40, 40, Rgba([245, 245, 245, 255]));
        let sample = sample_block_style(
            &img,
            Rect {
                x: 8,
                y: 8,
                width: 20,
                height: 12,
            },
        );
        assert!(!sample.is_complex_bg);
        assert_eq!(sample.bg_rgba, [245, 245, 245, 255]);
        assert_eq!(sample.fg_rgba, [18, 18, 20, 255]);
    }
}
