//! Windows.Media.Ocr backend.

use std::path::Path;

use anyhow::{Context, Result, anyhow};
use image::imageops::FilterType;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::core::HSTRING;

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

    let img =
        image::open(path).with_context(|| format!("không đọc được ảnh: {}", path.display()))?;
    let longest = img.width().max(img.height());
    let img = if longest > MAX_DIMENSION {
        img.resize(MAX_DIMENSION, MAX_DIMENSION, FilterType::Triangle)
    } else if longest < 1200 {
        // Phone photos of receipts are often small after cropping; upscaling
        // helps Windows OCR separate characters.
        let factor = (1200.0 / longest as f32).min(3.0);
        img.resize(
            (img.width() as f32 * factor) as u32,
            (img.height() as f32 * factor) as u32,
            FilterType::Lanczos3,
        )
    } else {
        img
    };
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

    let engine = create_engine()?;
    let language = engine
        .RecognizerLanguage()
        .ok()
        .and_then(|lang| lang.LanguageTag().ok())
        .map(|tag| tag.to_string());
    let result = engine.RecognizeAsync(&bitmap)?.join()?;
    Ok((rows_text(&result)?, language))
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

/// Receipts are tables: the label ("Tổng cộng") and its amount sit on the same
/// visual row, but Windows OCR may return them as separate lines, putting all
/// numbers far from their labels. Rebuild visual rows from line bounding boxes
/// so the parser sees `Tổng cộng 334.000` on one line.
///
/// Lines are merged only when they overlap vertically **and** do not overlap
/// horizontally — i.e. two columns of the same printed row. Stacked full-width
/// lines are kept apart because their x ranges overlap.
fn rows_text(result: &windows::Media::Ocr::OcrResult) -> Result<String> {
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
        return Ok(String::new());
    }

    text_lines.sort_by(|a, b| {
        a.top
            .partial_cmp(&b.top)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut rows: Vec<TextLine> = Vec::new();
    for line in text_lines {
        let mut target = None;
        for (index, row) in rows.iter().enumerate() {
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
                rows[index].words.extend(line.words);
                rows[index].left = rows[index].left.min(line.left);
                rows[index].right = rows[index].right.max(line.right);
                rows[index].top = rows[index].top.min(line.top);
                rows[index].bottom = rows[index].bottom.max(line.bottom);
            }
            None => rows.push(line),
        }
    }
    rows.sort_by(|a, b| {
        a.top
            .partial_cmp(&b.top)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut text = String::new();
    for row in &mut rows {
        push_row(&mut text, &mut row.words);
    }
    Ok(text)
}

fn push_row(text: &mut String, words: &mut Vec<Word>) {
    words.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            text.push(' ');
        }
        text.push_str(word.text.trim());
    }
    text.push('\n');
    words.clear();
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
