//! Image preprocessing shared by the Windows OCR and Tesseract engines.
//!
//! Receipt photos and small e-invoice screenshots rarely OCR well at their
//! original size. These helpers build upscaled colour passes plus grayscale
//! passes with table-grid removal, contrast stretching and sharpening.

use image::DynamicImage;
use image::imageops::FilterType;

/// Longest side allowed for OCR passes (Windows.Media.Ocr refuses > 2600 px).
pub(crate) const MAX_DIMENSION: u32 = 2400;
/// Enhanced passes for small e-invoice screenshots (`~450-550 px` wide), whose
/// table text is only 5-7 px tall, are OCR'd at up to 2400 px with a 5.5x cap.
const ENHANCED_TARGET: u32 = 2400;
const ENHANCED_MAX_ZOOM: f32 = 5.5;
const DARK_LINE_THRESHOLD: u8 = 200;

/// Grayscale, table-grid removal (optional), contrast stretch and sharpening
/// for small e-invoice screenshots. OCR still decides whether this pass wins.
pub(crate) fn prepare_enhanced(img: &DynamicImage, remove_lines: bool) -> (DynamicImage, f32, f32) {
    let (width, height) = (img.width(), img.height());
    let longest = width.max(height);
    if longest == 0 {
        return (img.clone(), 1.0, 1.0);
    }
    let mut gray = img.to_luma8();
    if remove_lines {
        gray = remove_table_lines(&gray);
    }
    let factor = if longest > MAX_DIMENSION {
        MAX_DIMENSION as f32 / longest as f32
    } else {
        (ENHANCED_TARGET as f32 / longest as f32).min(ENHANCED_MAX_ZOOM)
    };
    let processed = if (factor - 1.0).abs() < 0.01 {
        DynamicImage::ImageLuma8(gray)
    } else {
        let new_width = ((width as f32 * factor).round() as u32).max(1);
        let new_height = ((height as f32 * factor).round() as u32).max(1);
        DynamicImage::ImageLuma8(gray).resize_exact(new_width, new_height, FilterType::Lanczos3)
    };
    let processed = sharpen_image(&stretch_contrast(&processed));
    let scale_x = processed.width() as f32 / width as f32;
    let scale_y = processed.height() as f32 / height as f32;
    (processed, scale_x, scale_y)
}

/// Small coloured invoice text (e.g. the red MISA/HT numbers and grey labels)
/// loses strokes when converted with the usual luma formula. The darkest
/// channel keeps every ink pixel, which reads noticeably better after the
/// same contrast stretch/sharpen used by the enhanced pass.
pub(crate) fn prepare_min(img: &DynamicImage) -> (DynamicImage, f32, f32) {
    let (width, height) = (img.width(), img.height());
    let longest = width.max(height);
    if longest == 0 {
        return (img.clone(), 1.0, 1.0);
    }
    let rgb = img.to_rgb8();
    let mut gray = image::GrayImage::new(width, height);
    for (x, y, pixel) in rgb.enumerate_pixels() {
        gray.put_pixel(x, y, image::Luma([pixel[0].min(pixel[1]).min(pixel[2])]));
    }
    let stretched = stretch_contrast(&DynamicImage::ImageLuma8(gray));
    let factor = if longest > MAX_DIMENSION {
        MAX_DIMENSION as f32 / longest as f32
    } else {
        (ENHANCED_TARGET as f32 / longest as f32).min(ENHANCED_MAX_ZOOM)
    };
    let processed = if (factor - 1.0).abs() < 0.01 {
        stretched
    } else {
        let new_width = ((width as f32 * factor).round() as u32).max(1);
        let new_height = ((height as f32 * factor).round() as u32).max(1);
        stretched.resize_exact(new_width, new_height, FilterType::Lanczos3)
    };
    let processed = sharpen_image(&processed);
    let scale_x = processed.width() as f32 / width as f32;
    let scale_y = processed.height() as f32 / height as f32;
    (processed, scale_x, scale_y)
}

/// Remove thin horizontal/vertical table rules: long continuous dark runs
/// (allowing a 1 px gap for anti-aliasing) are painted white. Text strokes are
/// too short to match, while the grid lines otherwise cut through digits when
/// the image is upscaled.
fn remove_table_lines(gray: &image::GrayImage) -> image::GrayImage {
    let width = gray.width() as usize;
    let height = gray.height() as usize;
    if width == 0 || height == 0 {
        return gray.clone();
    }
    let mut pixels = gray.clone().into_raw();
    let min_horizontal = (width / 10).max(30);
    let min_vertical = (height / 25).max(15);

    for y in 0..height {
        let row = y * width;
        let mut x = 0;
        while x < width {
            if pixels[row + x] >= DARK_LINE_THRESHOLD {
                x += 1;
                continue;
            }
            let start = x;
            let mut last = x;
            let mut gaps = 0;
            while x < width {
                if pixels[row + x] < DARK_LINE_THRESHOLD {
                    last = x;
                    gaps = 0;
                } else {
                    gaps += 1;
                    if gaps > 1 {
                        break;
                    }
                }
                x += 1;
            }
            if last + 1 - start >= min_horizontal {
                let y0 = y.saturating_sub(1);
                let y1 = (y + 2).min(height);
                for yy in y0..y1 {
                    pixels[yy * width + start..=yy * width + last].fill(255);
                }
            }
        }
    }

    for x in 0..width {
        let mut y = 0;
        while y < height {
            if pixels[y * width + x] >= DARK_LINE_THRESHOLD {
                y += 1;
                continue;
            }
            let start = y;
            let mut last = y;
            let mut gaps = 0;
            while y < height {
                if pixels[y * width + x] < DARK_LINE_THRESHOLD {
                    last = y;
                    gaps = 0;
                } else {
                    gaps += 1;
                    if gaps > 1 {
                        break;
                    }
                }
                y += 1;
            }
            if last + 1 - start >= min_vertical {
                let x0 = x.saturating_sub(1);
                let x1 = (x + 2).min(width);
                for yy in start..=last {
                    pixels[yy * width + x0..yy * width + x1].fill(255);
                }
            }
        }
    }

    image::GrayImage::from_raw(width as u32, height as u32, pixels).unwrap_or_else(|| gray.clone())
}

/// Stretch the darkest/brightest 0.5% of pixels to 0/255.
fn stretch_contrast(img: &DynamicImage) -> DynamicImage {
    let mut luma = img.to_luma8();
    let mut hist = [0usize; 256];
    for pixel in luma.pixels() {
        hist[pixel[0] as usize] += 1;
    }
    let total: usize = hist.iter().sum();
    if total == 0 {
        return DynamicImage::ImageLuma8(luma);
    }
    let low_target = (total / 200).max(1);
    let high_target = total - low_target;
    let mut acc = 0usize;
    let mut low = 0u8;
    for (value, count) in hist.iter().enumerate() {
        acc += *count;
        if acc >= low_target {
            low = value as u8;
            break;
        }
    }
    acc = 0;
    let mut high = 255u8;
    for (value, count) in hist.iter().enumerate() {
        acc += *count;
        if acc >= high_target {
            high = value as u8;
            break;
        }
    }
    if high <= low.saturating_add(8) {
        return DynamicImage::ImageLuma8(luma);
    }
    let span = (high - low) as f32;
    for pixel in luma.pixels_mut() {
        let stretched = (pixel[0].saturating_sub(low) as f32) * 255.0 / span;
        pixel[0] = stretched.clamp(0.0, 255.0) as u8;
    }
    DynamicImage::ImageLuma8(luma)
}

fn sharpen_image(img: &DynamicImage) -> DynamicImage {
    let sharpened = image::imageops::filter3x3(
        &img.to_luma8(),
        &[0.0, -1.0, 0.0, -1.0, 5.0, -1.0, 0.0, -1.0, 0.0],
    );
    DynamicImage::ImageLuma8(sharpened)
}

/// Upscale a colour pass to `target` longest side (never above the OCR limit).
pub(crate) fn prepare_image(img: &DynamicImage, target: u32) -> (DynamicImage, f32, f32) {
    let (width, height) = (img.width(), img.height());
    let longest = width.max(height);
    if longest == 0 {
        return (img.clone(), 1.0, 1.0);
    }
    let factor = if longest > MAX_DIMENSION {
        MAX_DIMENSION as f32 / longest as f32
    } else if longest < target {
        (target as f32 / longest as f32).min(3.0)
    } else {
        1.0
    };
    if (factor - 1.0).abs() < 0.01 {
        return (img.clone(), 1.0, 1.0);
    }
    let new_width = ((width as f32 * factor).round() as u32).max(1);
    let new_height = ((height as f32 * factor).round() as u32).max(1);
    let resized = img.resize_exact(new_width, new_height, FilterType::Lanczos3);
    (
        resized,
        new_width as f32 / width as f32,
        new_height as f32 / height as f32,
    )
}
