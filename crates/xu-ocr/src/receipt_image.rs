//! Store a small lossy-WebP copy of a scanned receipt photo.
//!
//! Original phone photos are several megabytes; receipts are only kept so the
//! user can look back at the bill later. Images are resized to at most
//! [`MAX_SIDE`] px and re-encoded as lossy WebP under [`MAX_BYTES`]. If even
//! the smallest attempt is over the limit, nothing is stored and the caller
//! reports that instead of bloating the database.

use std::io::Cursor;
use std::path::Path;

use anyhow::{Context, Result, bail};
use image::DynamicImage;
use image::imageops::FilterType;
use image_webp::{ColorType, EncoderParams, WebPEncoder};

/// Longest side stored for preview.
pub const MAX_SIDE: u32 = 1600;
/// Hard cap for one stored image (compressed).
pub const MAX_BYTES: usize = 300 * 1024;
/// Stored MIME type (always lossy WebP).
pub const MIME: &str = "image/webp";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompressedReceipt {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Size of the original file on disk, for the UI hint.
    pub original_bytes: u64,
}

/// Compress a receipt image for storage. Tries 1600 px at quality 78 first;
/// falls back to lower quality and then smaller sides until the result fits
/// in [`MAX_BYTES`].
pub fn compress_receipt_image(path: &Path) -> Result<CompressedReceipt> {
    let original_bytes = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    let image = image::open(path)
        .with_context(|| format!("không đọc được ảnh hóa đơn: {}", path.display()))?;
    let source_width = image.width().max(1);
    let source_height = image.height().max(1);
    let longest = source_width.max(source_height);

    const ATTEMPTS: [(u32, u8); 5] = [
        (MAX_SIDE, 78),
        (MAX_SIDE, 62),
        (1280, 70),
        (1024, 65),
        (800, 60),
    ];
    for (target, quality) in ATTEMPTS {
        let target = target.min(MAX_SIDE);
        let scale = (target as f32 / longest as f32).min(1.0);
        let width = ((source_width as f32 * scale).round() as u32).max(1);
        let height = ((source_height as f32 * scale).round() as u32).max(1);
        let resized = if scale < 1.0 {
            image.resize_exact(width, height, FilterType::Triangle)
        } else {
            image.clone()
        };
        let bytes = encode_lossy_webp(&resized, quality)?;
        if bytes.len() <= MAX_BYTES {
            return Ok(CompressedReceipt {
                bytes,
                width: resized.width(),
                height: resized.height(),
                original_bytes,
            });
        }
    }
    bail!(
        "ảnh hóa đơn vẫn lớn hơn {} KB sau khi nén — không lưu ảnh, giao dịch vẫn được lưu bình thường",
        MAX_BYTES / 1024
    )
}

fn encode_lossy_webp(image: &DynamicImage, quality: u8) -> Result<Vec<u8>> {
    // Transparent screenshots: composite onto white so transparent pixels do
    // not turn black when flattened to RGB.
    let rgba = image.to_rgba8();
    let mut rgb = Vec::with_capacity((rgba.width() * rgba.height() * 3) as usize);
    for pixel in rgba.pixels() {
        let [r, g, b, a] = pixel.0;
        let alpha = a as u32;
        let blend =
            |channel: u8| -> u8 { ((channel as u32 * alpha + 255 * (255 - alpha)) / 255) as u8 };
        rgb.extend_from_slice(&[blend(r), blend(g), blend(b)]);
    }
    let mut out = Vec::new();
    let mut encoder = WebPEncoder::new(Cursor::new(&mut out));
    let mut params = EncoderParams::default();
    params.use_predictor_transform = true;
    params.use_lossy = true;
    params.lossy_quality = quality;
    encoder.set_params(params);
    encoder
        .encode(&rgb, image.width(), image.height(), ColorType::Rgb8)
        .context("không nén được ảnh hóa đơn sang WebP")?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise_png(path: &Path, width: u32, height: u32) {
        let mut buffer = image::RgbImage::new(width, height);
        let mut state: u32 = 0x1234_5678;
        for pixel in buffer.pixels_mut() {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let r = (state >> 16) as u8;
            let g = (state >> 8) as u8;
            let b = state as u8;
            *pixel = image::Rgb([r, g, b]);
        }
        buffer.save(path).unwrap();
    }

    #[test]
    fn compresses_receipt_to_small_webp() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("receipt.png");
        // A photo-like noisy image that would stay above the cap as PNG.
        noise_png(&source, 2400, 1200);
        let compressed = compress_receipt_image(&source).unwrap();
        assert!(
            compressed.bytes.len() <= MAX_BYTES,
            "{}",
            compressed.bytes.len()
        );
        assert_eq!(&compressed.bytes[..4], b"RIFF");
        assert_eq!(&compressed.bytes[8..12], b"WEBP");
        assert_eq!(compressed.width, 1600);
        assert_eq!(compressed.height, 800);
        assert!(compressed.original_bytes > compressed.bytes.len() as u64);

        // Decodes back as WebP with the stored dimensions.
        let decoded = image::load_from_memory(&compressed.bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (1600, 800));
    }

    #[test]
    fn keeps_small_receipt_dimensions() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("small.png");
        noise_png(&source, 400, 300);
        let compressed = compress_receipt_image(&source).unwrap();
        assert_eq!((compressed.width, compressed.height), (400, 300));
        assert!(compressed.bytes.len() <= MAX_BYTES);
    }
}
