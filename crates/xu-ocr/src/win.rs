//! Windows.Media.Ocr backend.

use std::path::Path;

use anyhow::{Context, Result, anyhow};
use image::DynamicImage;
use image::imageops::FilterType;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::{OcrEngine, OcrResult};
use windows::Storage::Streams::DataWriter;
use windows::core::HSTRING;

/// Normalised longest sides to try. Small receipts need different zoom levels:
/// a larger pass helps tiny date/total rows, while the smaller pass can avoid
/// over-blurring a low-resolution photo. Both candidates are scored by parsed
/// receipt fields and the better one wins.
const PASS_TARGETS: [u32; 2] = [1200, 2000];
/// Windows.Media.Ocr refuses images whose longest side exceeds 2600 px.
const MAX_DIMENSION: u32 = 2400;

pub fn available_languages() -> Result<Vec<String>> {
    init_winrt();
    let languages = OcrEngine::AvailableRecognizerLanguages()?;
    let mut tags = Vec::new();
    for language in languages {
        tags.push(language.LanguageTag()?.to_string());
    }
    tags.sort();
    Ok(tags)
}

pub fn recognize(path: &Path) -> Result<(String, Option<String>)> {
    init_winrt();

    let original =
        image::open(path).with_context(|| format!("không đọc được ảnh: {}", path.display()))?;
    let engine = create_engine()?;
    let language = engine
        .RecognizerLanguage()
        .ok()
        .and_then(|lang| lang.LanguageTag().ok())
        .map(|tag| tag.to_string());

    let mut best: Option<(i32, String)> = None;
    let mut seen_dimensions: Vec<(u32, u32)> = Vec::new();
    for target in PASS_TARGETS {
        let (processed, scale_x, scale_y) = prepare_image(&original, target);
        let dimensions = (processed.width(), processed.height());
        if seen_dimensions.contains(&dimensions) {
            continue;
        }
        seen_dimensions.push(dimensions);

        let result = ocr_bitmap(&engine, &processed)?;
        let mut rows = build_rows(&result)?;

        // Dot-matrix total amounts can be misread at full-page scale
        // (e.g. 207.900 -> 207.566). Re-OCR just the amount part of that row
        // at a higher zoom; the label stays as printed on the full pass.
        if let Some(index) = best_total_row(&rows) {
            if let Some(refined) =
                refine_total_row(&engine, &original, &rows[index], scale_x, scale_y)?
            {
                rows[index].text = refined;
            }
        }

        let text = rows
            .iter()
            .map(|row| row.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let score = score_text(&text);
        if best
            .as_ref()
            .map_or(true, |(best_score, _)| score > *best_score)
        {
            best = Some((score, text));
        }
    }

    Ok((best.map(|(_, text)| text).unwrap_or_default(), language))
}

/// Prefer the OCR pass that yields a confident total and the most other
/// receipt fields. Ties keep the earlier (smaller) pass.
fn score_text(text: &str) -> i32 {
    let fields = crate::parse_receipt_text(text);
    let mut score = 0;
    if let Some((_, priority)) = crate::total_confidence(text) {
        // A parsed total is worth far more than any ancillary field.
        score += 500 + priority * 10;
    }
    if fields.date.is_some() {
        score += 60;
    }
    if fields.invoice_number.is_some() {
        score += 15;
    }
    if fields.seller.is_some() {
        score += 5;
    }
    score
}

fn prepare_image(img: &DynamicImage, target: u32) -> (DynamicImage, f32, f32) {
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

fn ocr_bitmap(engine: &OcrEngine, img: &DynamicImage) -> Result<OcrResult> {
    let rgba = img.to_rgba8();
    let (width, height) = (rgba.width(), rgba.height());

    // Windows.Media.Ocr expects BGRA8. Receipts are opaque, so alpha is 255.
    let mut bgra = Vec::with_capacity((width * height * 4) as usize);
    for pixel in rgba.pixels() {
        bgra.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
    }

    let writer = DataWriter::new()?;
    writer.WriteBytes(&bgra)?;
    let buffer = writer.DetachBuffer()?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        width as i32,
        height as i32,
    )?;
    Ok(engine.RecognizeAsync(&bitmap)?.join()?)
}

struct Word {
    x: f32,
    width: f32,
    center_y: f32,
    height: f32,
    text: String,
}

struct TextLine {
    words: Vec<Word>,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

struct Row {
    text: String,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    words: Vec<Word>,
}

/// Receipts are tables: the label ("Tổng cộng") and its amount sit on the same
/// visual row, but Windows OCR may return them as separate lines, putting all
/// numbers far from their labels. Rebuild visual rows from line bounding boxes
/// so the parser sees `Tổng cộng 334.000` on one line.
///
/// Lines are merged only when they overlap vertically **and** do not overlap
/// horizontally — i.e. two columns of the same printed row. Stacked full-width
/// lines are kept apart because their x ranges overlap.
fn build_rows(result: &OcrResult) -> Result<Vec<Row>> {
    let lines = result.Lines()?;
    let mut text_lines: Vec<TextLine> = Vec::new();
    for index in 0..lines.Size()? {
        let line = lines.GetAt(index)?;
        let line_words = line.Words()?;
        let mut words = Vec::new();
        for word_index in 0..line_words.Size()? {
            let word = line_words.GetAt(word_index)?;
            let rect = word.BoundingRect()?;
            let text = word.Text()?.to_string();
            if text.trim().is_empty() {
                continue;
            }
            words.push(Word {
                x: rect.X,
                width: rect.Width,
                center_y: rect.Y + rect.Height / 2.0,
                height: rect.Height.max(1.0),
                text,
            });
        }
        if words.is_empty() {
            continue;
        }
        let left = words.iter().map(|w| w.x).fold(f32::MAX, f32::min);
        let right = words.iter().map(|w| w.x + w.width).fold(f32::MIN, f32::max);
        let top = words
            .iter()
            .map(|w| w.center_y - w.height / 2.0)
            .fold(f32::MAX, f32::min);
        let bottom = words
            .iter()
            .map(|w| w.center_y + w.height / 2.0)
            .fold(f32::MIN, f32::max);
        text_lines.push(TextLine {
            words,
            left,
            right,
            top,
            bottom,
        });
    }
    if text_lines.is_empty() {
        return Ok(Vec::new());
    }

    text_lines.sort_by(|a, b| {
        a.top
            .partial_cmp(&b.top)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut lines: Vec<TextLine> = Vec::new();
    for line in text_lines {
        let mut target = None;
        for (index, row) in lines.iter().enumerate() {
            let vertical = row.bottom.min(line.bottom) - row.top.max(line.top);
            let min_height = (row.bottom - row.top).min(line.bottom - line.top);
            if vertical < 0.4 * min_height {
                continue;
            }
            let horizontal = row.right.min(line.right) - row.left.max(line.left);
            let min_width = (row.right - row.left).min(line.right - line.left);
            if horizontal > 0.2 * min_width {
                continue;
            }
            target = Some(index);
            break;
        }
        match target {
            Some(index) => {
                lines[index].words.extend(line.words);
                lines[index].left = lines[index].left.min(line.left);
                lines[index].right = lines[index].right.max(line.right);
                lines[index].top = lines[index].top.min(line.top);
                lines[index].bottom = lines[index].bottom.max(line.bottom);
            }
            None => lines.push(line),
        }
    }
    lines.sort_by(|a, b| {
        a.top
            .partial_cmp(&b.top)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut rows = Vec::with_capacity(lines.len());
    for mut line in lines {
        line.words
            .sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
        let text = line
            .words
            .iter()
            .map(|word| word.text.trim())
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if text.is_empty() {
            continue;
        }
        rows.push(Row {
            text,
            left: line.left,
            right: line.right,
            top: line.top,
            bottom: line.bottom,
            words: line.words,
        });
    }
    Ok(rows)
}

fn best_total_row(rows: &[Row]) -> Option<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| row.text.chars().any(|ch| ch.is_ascii_digit()))
        .filter_map(|(index, row)| {
            crate::total_priority(&crate::fold(&row.text)).map(|priority| (priority, index))
        })
        .max_by_key(|(priority, index)| (*priority, std::cmp::Reverse(*index)))
        .map(|(_, index)| index)
}

/// Re-OCR only the amount part of a total row, zoomed in. Re-reading the whole
/// row including its Vietnamese label is fragile (skew can split the label and
/// number into reversed lines); the numeric column alone is read reliably.
fn refine_total_row(
    engine: &OcrEngine,
    original: &DynamicImage,
    row: &Row,
    scale_x: f32,
    scale_y: f32,
) -> Result<Option<String>> {
    let image_width = original.width() as f32;
    let image_height = original.height() as f32;
    let Some(word_index) = row
        .words
        .iter()
        .enumerate()
        .filter(|(_, word)| word.text.chars().any(|ch| ch.is_ascii_digit()))
        .max_by_key(|(index, word)| {
            (
                word.text.chars().filter(|ch| ch.is_ascii_digit()).count(),
                std::cmp::Reverse(*index),
            )
        })
        .map(|(index, _)| index)
    else {
        return Ok(None);
    };
    let row_left = row.left / scale_x;
    let row_right = row.right / scale_x;
    let row_top = row.top / scale_y;
    let row_bottom = row.bottom / scale_y;
    let row_height = (row_bottom - row_top).max(4.0);
    if row_right <= row_left || row_height <= 0.0 {
        return Ok(None);
    }

    let amount_left = row.words[word_index].x / scale_x;
    let pad_x = ((row_right - row_left).max(row_height) * 0.06)
        .max(image_width * 0.015)
        .max(8.0);
    let pad_y = (row_height * 0.35).max(6.0);
    let center_y = (row_top + row_bottom) / 2.0;
    let x0 = (amount_left - pad_x).floor().max(0.0) as u32;
    let x1 = image_width.ceil() as u32;
    let y0 = (center_y - row_height / 2.0 - pad_y).floor().max(0.0) as u32;
    let y1 = (center_y + row_height / 2.0 + pad_y)
        .ceil()
        .min(image_height) as u32;
    if x1 <= x0 + 6 || y1 <= y0 + 4 {
        return Ok(None);
    }

    let crop = original.crop_imm(x0, y0, x1 - x0, y1 - y0);
    let crop_width = crop.width() as f32;
    let crop_height = crop.height() as f32;
    let mut factor = (1000.0 / crop_width).clamp(2.0, 6.0);
    let longest = crop_width.max(crop_height) * factor;
    if longest > MAX_DIMENSION as f32 {
        factor *= MAX_DIMENSION as f32 / longest;
    }
    let new_width = (crop_width * factor).round().max(1.0) as u32;
    let new_height = (crop_height * factor).round().max(1.0) as u32;
    let zoomed = crop.resize_exact(new_width, new_height, FilterType::Lanczos3);

    let result = ocr_bitmap(engine, &zoomed)?;
    let rows = build_rows(&result)?;
    let Some(amount_row) = rows
        .iter()
        .max_by_key(|row| row.text.chars().filter(|ch| ch.is_ascii_digit()).count())
    else {
        return Ok(None);
    };
    let amount_text = amount_row.text.trim();
    let digits = amount_text.chars().filter(|ch| ch.is_ascii_digit()).count();
    let letters = amount_text
        .chars()
        .filter(|ch| ch.is_ascii_alphabetic())
        .count();
    if digits < 2 || letters > 3 {
        return Ok(None);
    }

    let prefix = row.words[..word_index]
        .iter()
        .map(|word| word.text.trim())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let patched = format!("{prefix} {amount_text}").trim().to_string();
    if crate::parse_receipt_text(&patched).total_minor.is_none() {
        return Ok(None);
    }
    Ok(Some(patched))
}

fn create_engine() -> Result<OcrEngine> {
    // Prefer Vietnamese; fall back to the user's profile languages and then
    // English. Numbers and dates still work with English OCR.
    for tag in ["vi-VN", "en-US"] {
        let language = match Language::CreateLanguage(&HSTRING::from(tag)) {
            Ok(language) => language,
            Err(_) => continue,
        };
        if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&language) {
            return Ok(engine);
        }
    }
    OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| {
        anyhow!(
            "Windows chưa có OCR engine. Vào Settings → Time & Language → Language & region \
             → thêm English (hoặc ngôn ngữ có gói OCR) kèm optional feature OCR. \
             Windows hiện không phát hành gói OCR tiếng Việt."
        )
    })
}

fn init_winrt() {
    // Tauri's UI thread is usually STA; a CLI thread is not initialized.
    // RPC_E_CHANGED_MODE means COM was already initialized differently, which
    // is fine for subsequent WinRT calls.
    unsafe {
        let _ = windows::Win32::System::WinRT::RoInitialize(
            windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
        );
    }
}
