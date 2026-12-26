//! Offline receipt OCR and Vietnamese receipt-field parsing.
//!
//! Two engines, both fully offline:
//!
//! * `Windows.Media.Ocr`, which ships with Windows 10/11 and needs no model
//!   download. Windows does **not** ship a Vietnamese OCR language pack, so it
//!   falls back to `en-US`: numbers and dates still work, but Vietnamese
//!   diacritics may be lost.
//! * An **optional** Tesseract pack (see [`tesseract`]) with `vie.traineddata`,
//!   installed separately by the user from the Settings screen. It is never
//!   bundled with Flowly, so the installer stays small and the pack can be
//!   removed again without touching the app.
//!
//! Real receipt images are **not** part of the repository. The smoke test in
//! `tests/ocr_local.rs` runs only when `packs/vn/tests/real/ocr_bill/` exists.

use std::path::Path;
use std::sync::OnceLock;

use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

pub mod receipt_image;
pub mod tesseract;

mod preprocess;
#[cfg(windows)]
mod win;

/// One expense line read from the receipt table. Money is in the receipt
/// currency's minor units (whole đồng for VND, cents for USD/CNY).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptItem {
    /// Item / product name as printed (empty when OCR lost the name column).
    pub name: String,
    /// Printed quantity kept as text (`2`, `0.914` kg, ...), when read.
    pub quantity: Option<String>,
    /// Unit price (`Giá` / `Đơn giá`) when the row prints it.
    pub unit_price_minor: Option<i64>,
    /// Line total (`Thành tiền`) when read.
    pub amount_minor: Option<i64>,
    /// Per-line VAT when printed separately on the row.
    pub vat_minor: Option<i64>,
    /// Printed VAT rate of the row, e.g. `8%` (Bách Hóa Xanh style).
    pub vat_rate: Option<String>,
    /// Saving on the row when a struck-through list price is printed next to
    /// the paid price (list price - paid price, times quantity).
    pub discount_minor: Option<i64>,
    /// Original OCR row, kept even if name/quantity columns were mangled.
    pub raw: String,
}

/// Fields the Add form needs. Money is in the currency's minor unit; for VND
/// that is whole đồng (VND has no subunit in this app).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiptFields {
    pub seller: Option<String>,
    /// `YYYY-MM-DD`.
    pub date: Option<String>,
    pub invoice_number: Option<String>,
    pub total_minor: Option<i64>,
    /// VAT already included in `total_minor`, when the receipt prints it.
    pub vat_minor: Option<i64>,
    /// Receipt-level saving (`Tiết kiệm`, `Giảm giá`, `Chiết khấu`), or the
    /// sum of the per-line struck-through price savings.
    pub discount_minor: Option<i64>,
    /// Cash rounding printed at the till (`Làm tròn`): cash paid - total.
    pub rounding_minor: Option<i64>,
    /// Expense lines read from the receipt table (name, quantity, unit price,
    /// line total, raw OCR row). Empty when the receipt has no readable table.
    #[serde(default)]
    pub items: Vec<ReceiptItem>,
    pub currency: String,
    pub raw_text: String,
    /// e.g. `vi-VN`, `en-US`.
    pub engine_language: Option<String>,
    pub warnings: Vec<String>,
}

/// OCR an image and parse receipt fields.
///
/// When the optional Vietnamese Tesseract pack is installed, both Tesseract
/// (multi-pass, Vietnamese diacritics) and Windows OCR are tried; the parse
/// with the strongest receipt fields wins. This prevents a weak Tesseract
/// pass on a hard photo from losing fields that the built-in Windows engine
/// reads reliably. Without the pack, only Windows OCR is used.
pub fn read_receipt(path: &Path) -> Result<ReceiptFields> {
    if let Some(engine) = tesseract::active() {
        let tesseract = tesseract::recognize_passes(&engine, path).and_then(|texts| {
            let mut fields = fuse_receipt_texts(&texts);
            fields.engine_language = Some(engine.language_label());
            Ok(fields)
        });
        let windows = read_receipt_windows(path);
        return match (tesseract, windows) {
            (Ok(tesseract), Ok(windows)) => Ok(prefer_receipt(tesseract, windows)),
            (Ok(tesseract), Err(_)) => Ok(tesseract),
            (Err(error), Ok(mut windows)) => {
                windows.warnings.insert(
                    0,
                    format!(
                        "Tesseract không chạy được ({}); đã dùng Windows OCR.",
                        format!("{error:#}")
                    ),
                );
                Ok(windows)
            }
            (Err(tesseract_error), Err(windows_error)) => Err(anyhow::anyhow!(
                "Tesseract: {tesseract_error:#}; Windows OCR: {windows_error:#}"
            )),
        };
    }
    let mut fields = read_receipt_windows(path)?;
    add_missing_windows_pack_warning(&mut fields);
    Ok(fields)
}

/// Pick the richer parsed receipt. Tesseract wins ties so a readable
/// Vietnamese receipt keeps its diacritics; Windows OCR wins only when it
/// recovers materially more fields/items (e.g. a low-resolution thermal bill
/// where Tesseract loses the total row).
fn prefer_receipt(tesseract: ReceiptFields, windows: ReceiptFields) -> ReceiptFields {
    if receipt_quality(&tesseract) >= receipt_quality(&windows) {
        return tesseract;
    }
    let mut windows = windows;
    let windows_vietnamese = windows
        .engine_language
        .as_deref()
        .is_some_and(|lang| lang.to_ascii_lowercase().starts_with("vi"));
    windows.warnings.insert(
        0,
        if windows_vietnamese {
            "Gói OCR tiếng Việt (Tesseract) đọc ảnh này chưa tốt bằng Windows OCR; đã dùng Windows OCR."
                .into()
        } else {
            "Gói OCR tiếng Việt (Tesseract) đọc ảnh này chưa tốt bằng Windows OCR; đã dùng Windows OCR (có thể thiếu dấu tiếng Việt)."
                .into()
        },
    );
    windows
}

fn receipt_quality(fields: &ReceiptFields) -> i32 {
    let mut score = 0;
    if let Some(seller) = &fields.seller {
        score += 12 + seller_quality(seller).clamp(-60, 80);
    }
    if fields.date.is_some() {
        score += 25;
    }
    if fields.invoice_number.is_some() {
        score += 15;
    }
    if fields.total_minor.is_some() {
        score += 45;
    }
    if fields.vat_minor.is_some() {
        score += 5;
    }
    if fields.discount_minor.is_some() {
        score += 5;
    }
    if fields.rounding_minor.is_some() {
        score += 2;
    }
    score += items_quality(&fields.items).clamp(-120, 320);
    if fields.items.is_empty() {
        score -= 8;
    }
    if let Some(consistent) = items_total_is_consistent(fields) {
        // A pass that invents an extra row (e.g. Tesseract reading one item
        // twice on `MOTA CAFE`: 125.000 vs printed 95.000) must not beat a
        // clean pass whose rows add up to the printed subtotal/total.
        score += if consistent { 60 } else { -60 };
    }
    score
}

/// Whether the parsed item line totals add up to the printed total, allowing
/// for a receipt-level discount deducted from the subtotal and/or VAT printed
/// separately from the item prices. Returns `None` when either side is absent
/// (nothing to check).
fn items_total_is_consistent(fields: &ReceiptFields) -> Option<bool> {
    let total = fields.total_minor?;
    let discount = fields.discount_minor.unwrap_or(0);
    let vat = fields.vat_minor.unwrap_or(0);
    let rounding = fields.rounding_minor.unwrap_or(0).abs();
    let targets = [
        total,
        total.saturating_add(discount),
        total.saturating_sub(vat),
        total.saturating_add(discount).saturating_sub(vat),
        total.saturating_sub(rounding),
    ];
    items_sum_matches(&fields.items, &targets)
}

fn prepare_pass_items(
    items: &mut Vec<ReceiptItem>,
    pass: &ReceiptFields,
    explicit_subtotal: Option<i64>,
    known_totals: &[i64],
) -> Option<bool> {
    if items.is_empty() {
        return None;
    }
    let mut targets = known_totals.to_vec();
    if let Some(subtotal) = explicit_subtotal {
        targets.push(subtotal);
    }
    if let Some(total) = pass.total_minor {
        let discount = pass.discount_minor.unwrap_or(0);
        let vat = pass.vat_minor.unwrap_or(0);
        let rounding = pass.rounding_minor.unwrap_or(0).abs();
        targets.extend([
            total,
            total.saturating_add(discount),
            total.saturating_sub(vat),
            total.saturating_add(discount).saturating_sub(vat),
            total.saturating_sub(rounding),
        ]);
    }
    if targets.is_empty() {
        return None;
    }
    let sum = items
        .iter()
        .map(|item| item.amount_minor)
        .sum::<Option<i64>>()?;
    if targets.iter().any(|target| (sum - target).abs() <= 2) {
        return Some(true);
    }
    for remove in 1..=2.min(items.len().saturating_sub(1)) {
        let remaining = &items[..items.len() - remove];
        let Some(remaining_sum) = remaining
            .iter()
            .map(|item| item.amount_minor)
            .sum::<Option<i64>>()
        else {
            continue;
        };
        let Some(matched_target) = targets
            .iter()
            .copied()
            .find(|target| (remaining_sum - target).abs() <= 2)
        else {
            continue;
        };
        // Only treat the trailing rows as a misread summary line when they
        // make up most of the receipt: a real product row dropped by mistake
        // (e.g. one 30.000 drink out of a 95.000 subtotal on `MOTA CAFE`) must
        // stay as a mismatch instead of silently trimming the bill to fit.
        let removed_sum = sum.saturating_sub(remaining_sum);
        if removed_sum.saturating_mul(2) > matched_target.abs() {
            items.truncate(items.len() - remove);
            return Some(true);
        }
    }
    Some(false)
}

fn items_sum_matches(items: &[ReceiptItem], targets: &[i64]) -> Option<bool> {
    if items.is_empty() {
        return None;
    }
    let sum = items
        .iter()
        .map(|item| item.amount_minor)
        .sum::<Option<i64>>()?;
    Some(targets.iter().any(|target| (sum - target).abs() <= 2))
}

#[cfg(windows)]
fn read_receipt_windows(path: &Path) -> Result<ReceiptFields> {
    let (texts, language) = win::recognize_passes(path)?;
    Ok(fuse_windows_passes(texts, language))
}

fn add_missing_windows_pack_warning(fields: &mut ReceiptFields) {
    if let Some(lang) = &fields.engine_language {
        if !lang.to_ascii_lowercase().starts_with("vi") {
            fields.warnings.push(format!(
                "Windows OCR không có gói tiếng Việt; đang dùng {lang}. Đã bỏ dấu tiếng Việt để tránh ký tự rác — hãy kiểm tra và sửa tay, hoặc cài gói OCR tiếng Việt (Tesseract) trong Cài đặt."
            ));
        }
    }
}

/// Fuse Windows OCR passes into one receipt parse. When the engine is not
/// Vietnamese (`en-US`, `zh-Hans-CN`, ...), diacritics are stripped from the
/// raw passes **before** parsing: Windows OCR guesses accents randomly
/// (`cåp`, `PIIÅN`, `Téag`), and plain ASCII Vietnamese is honest in the form.
/// A real `vi-VN` pass keeps its diacritics.
fn fuse_windows_passes(texts: Vec<String>, language: Option<String>) -> ReceiptFields {
    let vietnamese = language
        .as_deref()
        .is_some_and(|lang| lang.to_ascii_lowercase().starts_with("vi"));
    let texts: Vec<String> = if vietnamese {
        texts
    } else {
        texts.iter().map(|text| deaccent_vietnamese(text)).collect()
    };
    let mut fields = fuse_receipt_texts(&texts);
    fields.engine_language = language;
    fields
}

/// Remove Vietnamese diacritics while keeping the base letters:
/// `"Kem đánh răng"` → `"Kem danh rang"`, `"hành lá ngò gai"` → `"hanh la ngo gai"`.
/// `đ`/`Đ` are standalone letters (NFD does not decompose them) so they are
/// mapped explicitly; `ð`/`Ð` cover a common OCR stand-in. Combining marks are
/// dropped after NFD, which also cleans stray accents from non-Vietnamese
/// letters (å→a, é→e, ö→o). U+FFFD replacement glyphs are dropped.
pub fn deaccent_vietnamese(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.nfd() {
        if unicode_normalization::char::is_combining_mark(ch) || ch == '\u{fffd}' {
            continue;
        }
        match ch {
            'đ' | 'ð' => out.push('d'),
            'Đ' | 'Ð' => out.push('D'),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(not(windows))]
fn read_receipt_windows(path: &Path) -> Result<ReceiptFields> {
    let _ = path;
    Err(anyhow::anyhow!(
        "OCR chỉ hỗ trợ Windows (Windows.Media.Ocr); hãy cài gói Tesseract tiếng Việt."
    ))
}

/// OCR engine setup: Windows OCR languages plus an optional Tesseract pack.
pub fn ocr_status() -> tesseract::OcrStatus {
    tesseract::status()
}

/// Language tags of the OCR engines installed on this machine (e.g. `en-US`,
/// `vi-VN`). Empty on non-Windows.
pub fn available_languages() -> Result<Vec<String>> {
    #[cfg(windows)]
    {
        win::available_languages()
    }
    #[cfg(not(windows))]
    {
        Ok(Vec::new())
    }
}

/// Parse OCR text without touching an image. Useful for tests and for pasted
/// text from a receipt.
pub fn parse_receipt_text(text: &str) -> ReceiptFields {
    let currency = detect_currency(text).to_string();
    parse_receipt_text_in(text, &currency)
}

pub(crate) fn parse_receipt_text_in(text: &str, currency: &str) -> ReceiptFields {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let mut warnings = Vec::new();

    let seller = find_seller(&lines);
    let date = find_date(&lines);
    let invoice_number = find_invoice_number(&lines);
    let mut items = find_items(&lines, currency);
    fill_missing_vat_rates(&mut items);
    let line_discount = items
        .iter()
        .filter_map(|item| item.discount_minor)
        .sum::<i64>();
    let discount_minor = match find_receipt_discount(&lines, currency) {
        Some(explicit) if explicit > line_discount => Some(explicit),
        _ if line_discount > 0 => Some(line_discount),
        _ => None,
    };
    let mut total_minor = find_total(&lines, currency);
    let mut inferred_total = false;
    if total_minor.is_none() {
        if let Some(value) = infer_total_from_evidence(&lines, currency, &items, discount_minor) {
            total_minor = Some(value);
            inferred_total = true;
        }
    }
    let vat_minor = find_vat(&lines, total_minor, currency);
    let rounding_minor = find_rounding(&lines, total_minor, currency);

    if seller.is_none() {
        warnings.push("Không đọc được tên người bán — nhập tay nếu cần.".into());
    }
    if date.is_none() {
        warnings.push("Không đọc được ngày — kiểm tra lại.".into());
    }
    if total_minor.is_none() {
        warnings.push("Không đọc được tổng tiền — nhập tay.".into());
    } else if inferred_total {
        warnings.push(INFERRED_TOTAL_WARNING.into());
    }

    ReceiptFields {
        seller,
        date,
        invoice_number,
        total_minor,
        vat_minor,
        discount_minor,
        rounding_minor,
        items,
        currency: currency.to_string(),
        raw_text: text.to_string(),
        engine_language: None,
        warnings,
    }
}

fn text_lines(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect()
}

const INFERRED_TOTAL_WARNING: &str = "Tổng tiền chưa đọc trực tiếp — đã đối chiếu số học từ dòng hàng và số tiền khách đưa/thuế, hãy kiểm tra lại.";

fn seller_quality(seller: &str) -> i32 {
    let folded = fold(seller);
    let letters = seller.chars().filter(|ch| ch.is_alphabetic()).count() as i32;
    let mut score = letters.min(32);
    const COMPANY_HINTS: [&str; 16] = [
        "CONG TY",
        "CONGTY",
        "TNHH",
        "TSHH",
        "CO PHAN",
        "C0 PHAN",
        "SHOP",
        "MART",
        "CAFE",
        "STORE",
        "CUA HANG",
        "SIEU THI",
        "BAKERY",
        "NHA HANG",
        "DICH VU",
        "DOANH NGHIEP",
    ];
    if COMPANY_HINTS.iter().any(|hint| folded.contains(hint)) {
        score += 45;
    }
    for bad in [
        "FROM NO",
        "INVOICE NO",
        "SERIAL",
        "KY HIEU",
        "MAU SO",
        "THANH TOAN",
        "TICKET",
        "AIRLINE",
        "SO HOA DON",
        "SO HD",
    ] {
        if folded.contains(bad) {
            score -= 120;
        }
    }
    if seller.trim_end().ends_with(':') {
        score -= 60;
    }
    let suspicious = seller
        .chars()
        .filter(|ch| {
            matches!(
                ch,
                '|' | '%' | '€' | '©' | '•' | '±' | '[' | ']' | '{' | '}'
            )
        })
        .count() as i32;
    let mixed_tokens = seller
        .split_whitespace()
        .filter(|word| {
            word.chars().any(|ch| ch.is_ascii_digit())
                && word.chars().any(|ch| ch.is_ascii_alphabetic())
        })
        .count() as i32;
    score
        - suspicious * 6
        - mixed_tokens * 25
        - name_gibberish_penalty(seller).min(80)
}

/// Heuristic penalty for OCR gibberish in a parsed seller/item name.
///
/// Tesseract can return long strings of nonsense on a blurry thermal photo
/// (e.g. `Gold Kiwi ; Green Tea (Tra Kiwi) of eewawteteditsnsnn aman` or
/// `hatde fanaa spon nn nnn en fawn wenn nae Tra sữa vi | phúc bồn từ 1 30.`)
/// while still reading the total row correctly. Without a penalty those names
/// look "richer" because they contain more letters than a clean Windows OCR
/// name, so the bad Tesseract parse could win. Normal Vietnamese/English
/// product names (including `Highlands`, `Starbucks`, `Trà sữa trân châu`,
/// `Cà phê sữa đá`) score zero here.
fn name_gibberish_penalty(name: &str) -> i32 {
    let mut penalty = 0;
    let stray = name
        .chars()
        .filter(|ch| matches!(ch, '|' | ';' | '"' | '~' | '^' | '`' | '\\' | '¦'))
        .count() as i32;
    penalty += stray * 3;
    let plus = name.chars().filter(|ch| *ch == '+').count() as i32;
    penalty += plus * 2;

    let folded = fold(name);
    let tokens: Vec<&str> = folded
        .split(|ch: char| !ch.is_alphabetic())
        .filter(|token| !token.is_empty())
        .collect();
    let letters: usize = tokens.iter().map(|token| token.chars().count()).sum();
    if letters == 0 {
        return penalty.min(96);
    }
    let mut vowels_total = 0usize;
    for token in &tokens {
        let chars: Vec<char> = token.chars().collect();
        let vowels = chars
            .iter()
            .filter(|ch| matches!(**ch, 'A' | 'E' | 'I' | 'O' | 'U' | 'Y'))
            .count();
        vowels_total += vowels;
        if chars.len() >= 2 && vowels == 0 {
            // `nn`, `nnn`, `tsnsnn`: no Vietnamese or English product word is
            // written without a vowel (`KFC`/`XL` only cost a few points).
            penalty += 4;
        }
        if chars.len() >= 12 {
            penalty += 4;
        }
        // Long consonant runs (`tsnsnn`, `khkng`) and triple repeated
        // letters (`nnn`, `aaa`) are not product words.
        let mut cons_run = 0usize;
        let mut repeat_run = 0usize;
        let mut prev = '\0';
        let flush_cons = |run: usize, penalty: &mut i32| {
            if run >= 4 {
                *penalty += if run >= 5 { 6 } else { 4 };
            }
        };
        for &ch in &chars {
            let vowel = matches!(ch, 'A' | 'E' | 'I' | 'O' | 'U' | 'Y');
            if vowel {
                flush_cons(cons_run, &mut penalty);
                cons_run = 0;
            } else {
                cons_run += 1;
            }
            if ch == prev {
                repeat_run += 1;
            } else {
                repeat_run = 1;
            }
            if repeat_run == 3 {
                penalty += 3;
            }
            prev = ch;
        }
        flush_cons(cons_run, &mut penalty);
    }

    // A product name with too many fragments is usually an item row merged
    // with the next OCR line.
    if tokens.len() > 10 {
        penalty += 4;
    }
    if tokens.len() > 14 {
        penalty += 6;
    }
    if letters > 48 {
        penalty += 4;
    }
    if letters > 70 {
        penalty += 6;
    }
    // One size/pack number is normal (`Combo 2`, `size L`), two or more
    // numeric fragments inside a product name usually mean a swallowed row.
    let numeric_tokens = name
        .split_whitespace()
        .filter(|word| {
            let core = word.trim_matches(|ch: char| !ch.is_ascii_alphanumeric());
            core.chars().any(|ch| ch.is_ascii_digit())
        })
        .count();
    if numeric_tokens >= 2 {
        penalty += 6;
    }
    if letters >= 12 && vowels_total * 5 < letters {
        penalty += 5;
    }
    penalty.min(96)
}

fn invoice_quality(token: &str) -> i32 {
    let digits = token.chars().filter(char::is_ascii_digit).count() as i32;
    let letters = token.chars().filter(|ch| ch.is_alphabetic()).count() as i32;
    let mut score = digits.min(12) * 4;
    if letters == 0 {
        score += 12;
    } else {
        score -= letters * 3;
    }
    score
}

fn items_quality(items: &[ReceiptItem]) -> i32 {
    items
        .iter()
        .map(|item| {
            let letters = item.name.chars().filter(|ch| ch.is_alphabetic()).count() as i32;
            let mut score = letters.min(24);
            if letters >= 2 {
                score += 20;
            } else {
                score -= 10;
            }
            if item.amount_minor.is_some() {
                score += 18;
            }
            if item.unit_price_minor.is_some() {
                score += 6;
            }
            if item.quantity.is_some() {
                score += 2;
            }
            if item.vat_rate.is_some() {
                score += 1;
            }
            if item.name.chars().any(|ch| ch.is_ascii_digit()) && letters < 4 {
                score -= 5;
            }
            let folded = fold(&item.name);
            if [
                "CONG TY",
                "CONGTY",
                "NGAY",
                "THANG",
                "GIGI",
                "GIGT",
                "GTGT",
                "TONG",
                "THANH TOAN",
                "ACB",
                "CHI NHANH",
                "TIEN HANG",
                "TEN HANG",
                "TIET KIEM",
                "CHIET KHAU",
            ]
            .iter()
            .any(|needle| folded.contains(needle))
            {
                score -= 90;
            }
            if item
                .amount_minor
                .is_some_and(|amount| (1990..=2035).contains(&amount))
            {
                score -= 60;
            }
            if letters < 3 {
                score -= 25;
            }
            score - name_gibberish_penalty(&item.name).min(80)
        })
        .sum()
}

fn contains_amount_token(text: &str, target: i64, currency: &str) -> bool {
    for line in text.lines() {
        let normalized = normalize_amount_spacing(&normalize_ocr_zeros(line));
        if numbers_in(&normalized, currency)
            .into_iter()
            .any(|value| value == target)
        {
            return true;
        }
    }
    false
}

fn is_einvoice_text(joined: &str) -> bool {
    let folded = fold(joined);
    (folded.contains("HOA DON") || folded.contains("HOADON"))
        && (folded.contains("GTGT")
            || folded.contains("GIGT")
            || folded.contains("GIA TRI GIA TANG"))
}

/// Pick the currency by majority of the per-pass detections. A single OCR
/// pass can turn an `8`/`S` into `$` next to a VND amount (`870,000` read as
/// `$70,000`), so one noisy pass must not switch the whole receipt to USD.
/// Ties fall back to the previous joined-text detection.
fn detect_fused_currency(texts: &[&String], joined: &str) -> &'static str {
    let mut vnd = 0usize;
    let mut usd = 0usize;
    let mut cny = 0usize;
    for text in texts {
        match detect_currency(text) {
            "USD" => usd += 1,
            "CNY" => cny += 1,
            _ => vnd += 1,
        }
    }
    let max = vnd.max(usd).max(cny);
    let winners = usize::from(vnd == max) + usize::from(usd == max) + usize::from(cny == max);
    if winners != 1 {
        return detect_currency(joined);
    }
    if vnd == max {
        "VND"
    } else if usd == max {
        "USD"
    } else {
        "CNY"
    }
}

/// Fuse field candidates from every OCR preprocessing pass. A single pass on
/// a small e-invoice screenshot usually gets only part of the form right
/// (one pass has the total label, another the seller, another the item row),
/// so each field is chosen by confidence and cross-checked arithmetic.
pub(crate) fn fuse_receipt_texts(texts: &[String]) -> ReceiptFields {
    let texts: Vec<&String> = texts
        .iter()
        .filter(|text| !text.trim().is_empty())
        .collect();
    if texts.is_empty() {
        return parse_receipt_text("");
    }
    if texts.len() == 1 {
        return parse_receipt_text(texts[0]);
    }
    let joined = texts
        .iter()
        .map(|text| text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let currency = detect_fused_currency(&texts, &joined).to_string();
    let passes: Vec<ReceiptFields> = texts
        .iter()
        .map(|text| parse_receipt_text_in(text, &currency))
        .collect();
    let pass_lines: Vec<Vec<&str>> = texts.iter().map(|text| text_lines(text)).collect();
    let exempt = vat_is_exempt(&joined);
    let loose_vats: Vec<Option<i64>> = pass_lines
        .iter()
        .map(|lines| find_vat_candidate(lines, &currency))
        .collect();

    let seller = passes
        .iter()
        .filter_map(|pass| pass.seller.as_ref())
        .map(|seller| (seller_quality(seller), seller.clone()))
        .filter(|(quality, _)| *quality > 0)
        .max_by_key(|(quality, _)| *quality) // ties keep last; fine
        .map(|(_, seller)| seller);

    let mut subtotal_votes: Vec<(i64, i32, usize)> = Vec::new();
    for lines in &pass_lines {
        let Some((value, priority)) = find_subtotal(lines, &currency) else {
            continue;
        };
        match subtotal_votes
            .iter_mut()
            .find(|(known, _, _)| *known == value)
        {
            Some((_, score, count)) => {
                *score += priority;
                *count += 1;
            }
            None => subtotal_votes.push((value, priority, 1)),
        }
    }
    let explicit_subtotal = subtotal_votes
        .iter()
        .max_by_key(|(_, score, count)| *score + *count as i32 * 90)
        .map(|(value, _, _)| *value);

    let mut date_votes: Vec<(String, usize)> = Vec::new();
    for pass in &passes {
        let Some(date) = &pass.date else {
            continue;
        };
        match date_votes.iter_mut().find(|(known, _)| known == date) {
            Some((_, count)) => *count += 1,
            None => date_votes.push((date.clone(), 1)),
        }
    }
    let mut date = None;
    let mut date_best = 0usize;
    for (value, count) in &date_votes {
        if *count > date_best {
            date_best = *count;
            date = Some(value.clone());
        }
    }

    let mut invoice_votes: Vec<(String, i32, usize)> = Vec::new();
    for pass in &passes {
        let Some(invoice) = &pass.invoice_number else {
            continue;
        };
        let base = invoice_quality(invoice);
        match invoice_votes
            .iter_mut()
            .find(|(known, _, _)| known == invoice)
        {
            Some((_, score, count)) => {
                *score += base;
                *count += 1;
            }
            None => invoice_votes.push((invoice.clone(), base, 1)),
        }
    }
    let invoice_number = invoice_votes
        .iter()
        .max_by_key(|(_, score, count)| *score + *count as i32 * 2)
        .map(|(value, _, _)| value.clone());

    let known_totals: Vec<i64> = pass_lines
        .iter()
        .filter_map(|lines| total_candidate(lines, &currency).map(|(value, _)| value))
        .collect();
    let mut items: Vec<ReceiptItem> = Vec::new();
    let mut best_items_quality: Option<i32> = None;
    for pass in &passes {
        let mut candidate_items = pass.items.clone();
        // Prefer rows that add up to the pass's own total, a total read by
        // another pass, or the fused subtotal. A trailing summary line read as
        // an item (`Eng ttn; — 181854` on Bách Hóa Xanh) is trimmed when the
        // remaining rows then match; otherwise the extra row would win on item
        // count alone.
        let consistent =
            prepare_pass_items(&mut candidate_items, pass, explicit_subtotal, &known_totals);
        let quality = items_quality(&candidate_items);
        let score = quality
            + match consistent {
                Some(true) => 120,
                Some(false) => -120,
                None => 0,
            };
        // Later passes are the stronger pre-processed variants; on an equal
        // score prefer the later one (`cafe PHUONG HOANG LUA` over garbage from
        // the raw pass).
        if best_items_quality.map_or(true, |best| score >= best) {
            best_items_quality = Some(score);
            items = candidate_items;
        }
    }
    let items_sum: Option<i64> =
        if !items.is_empty() && items.iter().all(|item| item.amount_minor.is_some()) {
            Some(items.iter().filter_map(|item| item.amount_minor).sum())
        } else {
            None
        };
    let discount_minor = passes.iter().find_map(|pass| pass.discount_minor);

    // 1. Total candidates with an explicit total label, cross-checked against
    //    the item rows and VAT when available.
    let mut best_total: Option<(i32, i64)> = None;
    for (index, lines) in pass_lines.iter().enumerate() {
        let Some((value, priority)) = total_candidate(lines, &currency) else {
            continue;
        };
        let mut rank = priority * 10;
        let vat = passes[index].vat_minor.or(loose_vats[index]);
        if let Some(sub) = explicit_subtotal {
            if let Some(vat) = vat {
                if (value - (sub + vat)).abs() <= 2 {
                    rank += 100;
                }
            }
        }
        if let Some(sum) = items_sum {
            if let Some(vat) = vat {
                if (value - (sum + vat)).abs() <= 2 {
                    rank += 90;
                }
            }
            if value == sum {
                rank += if exempt { 90 } else { 30 };
            }
            if value < sum {
                rank -= 150;
            }
        }
        if best_total.map_or(true, |(best_rank, best_value)| {
            rank > best_rank || (rank == best_rank && value > best_value)
        }) {
            best_total = Some((rank, value));
        }
    }
    let mut total = best_total.map(|(_, value)| value);
    let mut inferred_total = false;
    if total.is_none() {
        // 1b. Plain-receipt fallback: only when a printed payment/change line
        //     corroborates the sum of the item rows (no guessing from a lone
        //     receipt total that OCR cropped).
        let all_lines: Vec<&str> = pass_lines
            .iter()
            .flat_map(|lines| lines.iter().copied())
            .collect();
        if let Some(value) =
            infer_total_from_evidence(&all_lines, &currency, &items, discount_minor)
        {
            total = Some(value);
            inferred_total = true;
        }
    }
    if total.is_none() && is_einvoice_text(&joined) {
        // 2. Arithmetic fallback for e-invoices whose total row was mangled:
        //    item line totals + VAT (or item totals alone when VAT is exempt).
        if let Some(sum) = items_sum {
            if exempt {
                total = Some(sum);
                inferred_total = true;
            } else {
                let mut best_vat: Option<(i32, i64)> = None;
                for vat in loose_vats.iter().flatten().copied() {
                    if vat <= 0 {
                        continue;
                    }
                    let candidate = sum.saturating_add(vat);
                    let mut rank = 0;
                    if texts
                        .iter()
                        .any(|text| contains_amount_token(text, candidate, &currency))
                    {
                        rank += 50;
                    }
                    let ratio = vat as f64 / sum as f64;
                    for (rate, tolerance) in
                        [(0.05, 0.01), (0.08, 0.01), (0.10, 0.012), (0.20, 0.015)]
                    {
                        if (ratio - rate).abs() <= tolerance {
                            rank += 20;
                        }
                    }
                    if best_vat.map_or(true, |(best_rank, best_value)| {
                        rank > best_rank || (rank == best_rank && vat > best_value)
                    }) {
                        best_vat = Some((rank, vat));
                    }
                }
                if let Some((_, vat)) = best_vat {
                    total = Some(sum.saturating_add(vat));
                    inferred_total = true;
                }
            }
        }
        if total.is_none() {
            if let Some(sub) = explicit_subtotal {
                let mut best_vat: Option<(i32, i64)> = None;
                for vat in loose_vats.iter().flatten().copied() {
                    if vat <= 0 {
                        continue;
                    }
                    let candidate = sub.saturating_add(vat);
                    let mut rank = 0;
                    if texts
                        .iter()
                        .any(|text| contains_amount_token(text, candidate, &currency))
                    {
                        rank += 50;
                    }
                    if best_vat.map_or(true, |(best_rank, best_value)| {
                        rank > best_rank || (rank == best_rank && vat > best_value)
                    }) {
                        best_vat = Some((rank, vat));
                    }
                }
                if let Some(vat) = best_vat.map(|(_, vat)| vat) {
                    total = Some(sub.saturating_add(vat));
                    inferred_total = true;
                } else if exempt {
                    total = Some(sub);
                    inferred_total = true;
                }
            }
        }
    }

    // 3. VAT: re-evaluate every pass against the fused total, preferring an
    //    amount that makes `items + VAT == total` or `subtotal + VAT == total`.
    let mut vat: Option<i64> = None;
    if let (Some(total_value), false) = (total, exempt) {
        let mut vat_votes: Vec<(i64, i32, i32)> = Vec::new();
        for lines in &pass_lines {
            let Some(value) = find_vat(lines, Some(total_value), &currency) else {
                continue;
            };
            let mut score = 1;
            if let Some(sum) = items_sum {
                if (total_value - (sum + value)).abs() <= 2 {
                    score += 100;
                }
            }
            if let Some(sub) = explicit_subtotal {
                if (total_value - (sub + value)).abs() <= 2 {
                    score += 110;
                }
            }
            match vat_votes.iter_mut().find(|(known, _, _)| *known == value) {
                Some((_, total_score, count)) => {
                    *total_score += score;
                    *count += 1;
                }
                None => vat_votes.push((value, score, 1)),
            }
        }
        vat = vat_votes
            .iter()
            .max_by_key(|(_, score, count)| *score + *count)
            .map(|(value, _, _)| *value);
    }

    let subtotal_verified = explicit_subtotal.is_some_and(|sub| match (total, vat) {
        (Some(total_value), Some(vat_value)) => total_value == sub.saturating_add(vat_value),
        (Some(total_value), None) if exempt => total_value == sub,
        _ => false,
    });
    let mut reconciled_item = false;
    let mut synthesized_item = false;
    if let Some(sub) = explicit_subtotal.filter(|_| subtotal_verified && is_einvoice_text(&joined))
    {
        if items.is_empty() && sub > 0 {
            let raw = pass_lines
                .iter()
                .flatten()
                .find(|line| {
                    looks_like_subtotal_label(&collapse_spaces(&fold(line)))
                        && numbers_in_amount_line(line, &currency).contains(&sub)
                })
                .map(|line| (*line).to_string())
                .unwrap_or_default();
            items.push(ReceiptItem {
                name: "(không rõ tên hàng)".into(),
                quantity: Some("1".into()),
                unit_price_minor: Some(sub),
                amount_minor: Some(sub),
                vat_minor: None,
                vat_rate: None,
                discount_minor: None,
                raw,
            });
            synthesized_item = true;
        } else if items.len() == 1 {
            if let Some(item) = items.first_mut() {
                let single = item
                    .quantity
                    .as_deref()
                    .map_or(true, |quantity| matches!(quantity, "1" | "1.00" | "1,00"));
                let amount_matches =
                    item.unit_price_minor.is_none() || item.unit_price_minor == item.amount_minor;
                if item.amount_minor != Some(sub) && single && amount_matches && sub > 0 {
                    item.unit_price_minor = Some(sub);
                    item.amount_minor = Some(sub);
                    reconciled_item = true;
                }
            }
        }
    }

    let rounding_minor = passes.iter().find_map(|pass| pass.rounding_minor);

    let raw_index = passes
        .iter()
        .enumerate()
        .max_by_key(|(_, pass)| {
            let mut score = items_quality(&pass.items);
            if pass.total_minor.is_some() {
                score += 180;
            }
            if pass.vat_minor.is_some() {
                score += 30;
            }
            if pass.date.is_some() {
                score += 60;
            }
            if pass.invoice_number.is_some() {
                score += 20;
            }
            if let Some(seller) = &pass.seller {
                score += seller_quality(seller).max(0);
            }
            score
        })
        .map(|(index, _)| index)
        .unwrap_or(0);
    let raw_text = texts[raw_index].clone();

    let mut warnings = Vec::new();
    if seller.is_none() {
        warnings.push("Không đọc được tên người bán — nhập tay nếu cần.".into());
    }
    if date.is_none() {
        warnings.push("Không đọc được ngày — kiểm tra lại.".into());
    }
    if total.is_none() {
        warnings.push("Không đọc được tổng tiền — nhập tay.".into());
    } else if inferred_total {
        warnings.push(INFERRED_TOTAL_WARNING.into());
    }
    if synthesized_item {
        warnings.push(
            "Không đọc được dòng hàng — đã tạo một dòng từ tổng tiền hàng, hãy kiểm tra và sửa tên hàng."
                .into(),
        );
    } else if reconciled_item {
        warnings.push(
            "Giá trị dòng hàng chưa đọc trực tiếp — đã đối chiếu theo tổng tiền hàng, hãy kiểm tra lại."
                .into(),
        );
    }

    ReceiptFields {
        seller,
        date,
        invoice_number,
        total_minor: total,
        vat_minor: vat,
        discount_minor,
        rounding_minor,
        items,
        currency,
        raw_text,
        engine_language: None,
        warnings,
    }
}

fn fold(text: &str) -> String {
    text.nfd()
        .filter(|ch| !unicode_normalization::char::is_combining_mark(*ch))
        .collect::<String>()
        .replace('đ', "d")
        .replace('Đ', "D")
        .to_uppercase()
}

fn digit_count(text: &str) -> usize {
    text.chars().filter(char::is_ascii_digit).count()
}

fn detect_currency(text: &str) -> &'static str {
    static DOLLARS: OnceLock<Regex> = OnceLock::new();
    static VND_TOKEN: OnceLock<Regex> = OnceLock::new();
    static USD_TOKEN: OnceLock<Regex> = OnceLock::new();
    static CNY_TOKEN: OnceLock<Regex> = OnceLock::new();
    let upper = fold(text);
    // Require currency codes to be standalone tokens: OCR frequently turns a
    // tax code into `031$63$2$1` or `VSD`, which is not a dollar/yen amount.
    let has_vnd = VND_TOKEN
        .get_or_init(|| Regex::new(r"\bVND\b").expect("static VND regex"))
        .is_match(&upper);
    let has_cny = upper.contains('¥')
        || upper.contains('￥')
        || upper.contains('元')
        || upper.contains("人民币")
        || CNY_TOKEN
            .get_or_init(|| Regex::new(r"\b(?:CNY|RMB)\b").expect("static CNY regex"))
            .is_match(&upper);
    if has_vnd && !has_cny {
        return "VND";
    }
    if has_cny {
        return "CNY";
    }
    let explicit_usd = USD_TOKEN
        .get_or_init(|| Regex::new(r"\bUSD\b|\bUS\$").expect("static USD regex"))
        .is_match(&upper);
    // A lone "$" is often a misread "Số" (e.g. "$0: HD01") or part of a code
    // ("031$63$2$1"), so require a real amount not glued to a word/number.
    let dollar_amount = DOLLARS
        .get_or_init(|| {
            Regex::new(r"(?:^|[^A-Z0-9])\$\s*\d[\d.,]*\d").expect("static dollar regex")
        })
        .is_match(&upper);
    if explicit_usd || dollar_amount {
        "USD"
    } else {
        "VND"
    }
}

fn find_seller(lines: &[&str]) -> Option<String> {
    const SELLER_HINTS: [&str; 19] = [
        "SHOP",
        "CAFE",
        "COFFEE",
        "MART",
        "STORE",
        "CUA HANG",
        "SIEU THI",
        "TNHH",
        "TSHH",
        "CONG TY",
        "CONGTY",
        "CO PHAN",
        "NHA HANG",
        "BAKERY",
        "BACH HOA",
        "KEKO",
        "KARAOKE",
        "DICH VU",
        "DOANH NGHIEP",
    ];
    // Receipt headers put the shop after the title, e.g.
    // "PHIẾU THANH TOÁN BÁCH HÓA XANH". OCR may mangle "PHIẾU", so key off
    // "THANH TOÁN" and take the remaining words. Skip pure-title lines.
    for line in lines.iter().take(6) {
        let words: Vec<&str> = line.split_whitespace().collect();
        let folded_words: Vec<String> = words.iter().map(|word| fold(word)).collect();
        let start = folded_words
            .windows(2)
            .position(|pair| pair[0] == "THANH" && pair[1] == "TOAN")
            .map(|index| index + 2);
        let Some(start) = start else { continue };
        let tail = words[start..]
            .iter()
            .copied()
            .filter(|word| word.chars().any(|ch| ch.is_alphabetic()))
            .collect::<Vec<_>>();
        if tail.is_empty() {
            continue;
        }
        let seller = collapse_spaces(&tail.join(" "));
        let seller = seller.trim_matches(|ch: char| ch == '*' || ch == '-' || ch.is_whitespace());
        if plausibly_seller(seller) {
            return Some(seller.to_string());
        }
    }
    // Explicit seller labels on invoices: "Đơn vị bán hàng: ...", "Người bán
    // hàng: ...", "Nơi xuất vé: ..." (the value may be on the same line or the
    // line below).
    const SELLER_LABELS: [&str; 5] = [
        "DON VI BAN HANG",
        "NGUOI BAN HANG",
        "TEN NGUOI BAN",
        "NOI XUAT VE",
        "DON VI CUNG CAP",
    ];
    for (index, line) in lines.iter().take(18).enumerate() {
        let folded = fold(line);
        let Some(label) = SELLER_LABELS.iter().find(|label| folded.contains(**label)) else {
            continue;
        };
        let colon_value = line
            .split_once(':')
            .map(|(_, rest)| rest.trim())
            .filter(|rest| !rest.is_empty());
        let rest_after_label = folded
            .split_once(label)
            .map(|(_, rest)| {
                rest.trim_matches(|ch: char| {
                    ch == ':' || ch == '.' || ch == '-' || ch.is_whitespace()
                })
            })
            .unwrap_or("");
        let candidate = colon_value.or_else(|| {
            if rest_after_label.is_empty() {
                lines
                    .get(index + 1)
                    .map(|next| next.trim())
                    .filter(|next| plausibly_seller(next))
            } else {
                Some(line.trim())
            }
        });
        if let Some(value) = candidate {
            if plausibly_seller(value) {
                let cleaned = value.trim_matches(|ch: char| {
                    ch == '*' || ch == '-' || ch == ':' || ch.is_whitespace()
                });
                return Some(collapse_spaces(cleaned));
            }
        }
    }
    // Brand lines such as "NANA SHOP - HÀNG XÁCH TAY" sit below the print
    // header, so look for a shop keyword before falling back to the first line.
    for line in lines.iter().take(18) {
        let folded = fold(line);
        if folded.contains("PHIEU THANH TOAN") || folded.contains("PHIEU TINH TIEN") {
            continue;
        }
        // A title line such as "HÓA ĐƠN GIÁ TRỊ GIA TĂNG" is not the seller,
        // but an e-invoice seller name can itself contain "HÓA ĐƠN ĐIỆN TỬ"
        // ("CÔNG TY CỔ PHẦN CÔNG NGHỆ HÓA ĐƠN ĐIỆN TỬ HT").
        let company = folded.contains("CONG TY")
            || folded.contains("TNHH")
            || folded.contains("CO PHAN")
            || folded.contains("DOANH NGHIEP");
        if folded.contains("HOA DON") && !company {
            continue;
        }
        if SELLER_HINTS.iter().any(|hint| folded.contains(hint)) && plausibly_seller(line) {
            return Some(clean_seller_line(line));
        }
    }
    for line in lines.iter().take(8) {
        let folded = fold(line);
        // The item table starts here; product rows below the header are not
        // the seller (OCR on `images (2).jpg` puts a garment row there).
        if line.contains('|')
            || folded.contains("MAT HANG")
            || folded.contains("MOT HANG")
            || folded.contains("T.TIEN")
            || folded.contains("T TIEN")
        {
            break;
        }
        if folded.contains("BAN HANG") && !SELLER_HINTS.iter().any(|hint| folded.contains(hint)) {
            continue;
        }
        if folded.contains("HOA DON")
            || folded.contains("PHIEU")
            || folded.contains("THANH TOAN")
            || folded.contains("NGAY")
            || folded.contains("DIEN THOAI")
            || folded.contains("DIA CHI")
            || folded.contains("HOTLINE")
            || folded.contains("WWW.")
            || folded.contains("HTTP")
            || folded.contains("MA SO THUE")
            || folded.contains("MST")
            || folded.contains("KY HIEU")
            || folded.contains("SERIAL")
            || folded.contains("MAU SO")
            || folded.contains("FROM NO")
            || folded.contains("INVOICE")
            || folded.contains("MAT HANG")
            || folded.contains("T.TIEN")
            || folded.contains("T TIEN")
            || folded.contains("DON GIA")
            || folded.contains("SO LUONG")
            || folded.contains("GIA BAN")
            || folded.contains("KHACH HANG")
            || folded.contains("THU NGAN")
            || folded.contains("NHAN VIEN")
            || folded.contains("IN LUC")
            || folded.contains("IN /AC")
            || folded.contains("GIO VAO")
            || folded.contains("GIO RA")
            || folded == "BAN HANG"
            || (folded.contains("VAT") && folded.contains("TIEN"))
            || (folded.contains("AIRLINES") && !folded.contains("CONG TY"))
            || folded.starts_with("DC ")
            || folded.starts_with("DT ")
        {
            continue;
        }
        // Street addresses and phone numbers are not seller names.
        if folded.contains("DUONG ")
            || folded.contains("PHUONG ")
            || folded.contains("QUAN ")
            || folded.contains("KHU PHO")
            || folded.contains("TP.")
            || folded.contains("TINH ")
            || folded.contains(" P.")
            || folded.contains(" Q.")
            || digit_count(line) >= 6
            || line.contains('|')
            || line.chars().any(|ch| {
                matches!(
                    ch,
                    '<' | '>'
                        | '‹'
                        | '›'
                        | '{'
                        | '}'
                        | '['
                        | ']'
                        | '~'
                        | '^'
                        | '@'
                        | '#'
                        | '='
                        | '\\'
                )
            })
        {
            continue;
        }
        let letters = line.chars().filter(|ch| ch.is_alphabetic()).count();
        let trimmed = line.trim_matches(|ch: char| ch == '*' || ch == '-' || ch.is_whitespace());
        let single_letter_tokens = trimmed
            .split_whitespace()
            .filter(|word| word.chars().filter(|ch| ch.is_alphabetic()).count() == 1)
            .count();
        if letters >= 5
            && single_letter_tokens == 0
            && trimmed.chars().count() >= 5
            && trimmed.chars().count() <= 80
        {
            return Some(collapse_spaces(trimmed));
        }
    }
    None
}

/// A company line on an e-invoice often carries a label prefix and a serial
/// code in the same OCR row: "y' : Cöngty TSHH Du ... OIGTKT3004". Start at
/// the company keyword, fix common company-form misreads, and drop the
/// trailing form/serial code so the field stays editable and useful.
fn clean_seller_line(line: &str) -> String {
    let words: Vec<&str> = line
        .split_whitespace()
        .map(|word| word.trim_matches(|ch: char| matches!(ch, '*' | '-' | ':' | '.' | '_')))
        .filter(|word| !word.is_empty())
        .collect();
    let start = words
        .iter()
        .position(|word| {
            let folded = fold(word);
            folded.contains("CONGTY")
                || folded == "CONG"
                || folded == "CTY"
                || folded == "TNHH"
                || folded == "TSHH"
                || (folded == "CO" && words.iter().any(|w| fold(w) == "PHAN"))
                || folded.starts_with("CONGTY")
        })
        .unwrap_or(0);
    let mut cleaned: Vec<String> = Vec::new();
    for word in &words[start..] {
        let folded = fold(word);
        // Trailing invoice form code such as "O1GTKT3 004" / "OIGTKT3004".
        if !cleaned.is_empty()
            && (folded.starts_with("OIGTK")
                || folded.starts_with("01GTK")
                || (folded.chars().filter(char::is_ascii_digit).count() >= 3
                    && folded.chars().any(|ch| ch.is_ascii_alphabetic())))
        {
            break;
        }
        let fixed = if folded == "CONGTY" {
            "CONG TY".to_string()
        } else if folded == "C0" {
            "CO".to_string()
        } else if folded == "TSHH" {
            "TNHH".to_string()
        } else {
            (*word).to_string()
        };
        cleaned.push(fixed);
    }
    let value = collapse_spaces(&cleaned.join(" "));
    let trimmed = value
        .trim_matches(|ch: char| {
            ch == ':' || ch == '-' || ch == '*' || ch == '.' || ch == '_' || ch.is_whitespace()
        })
        .to_string();
    if trimmed.is_empty() {
        collapse_spaces(line)
    } else {
        trimmed
    }
}

fn plausibly_seller(line: &str) -> bool {
    let folded = fold(line);
    if [
        "DUONG ",
        "PHUONG ",
        "QUAN ",
        "KHU PHO",
        "TP.",
        "HOTLINE",
        "DIEN THOAI",
        "FROM NO",
        "INVOICE NO",
        "SERIAL",
        "KY HIEU",
        "MAU SO",
        "TAX CODE",
        "TEL.",
        "TEL:",
        "HTTP",
        "WWW.",
        "SO HOA DON",
        "DON VI TINH",
        "TEN HANG HOA",
        "THANH TIEN",
        "SO LUONG",
        "STT TEN HANG",
    ]
    .iter()
    .any(|needle| folded.contains(needle))
    {
        return false;
    }
    if folded.contains("KHACH HANG")
        || folded.contains("THU NGAN")
        || folded.contains("NHAN VIEN")
        || folded.contains("IN LUC")
        || folded.contains("IN /AC")
        || folded.contains("GIO VAO")
        || folded.contains("GIO RA")
    {
        return false;
    }
    if folded.contains("HOA DON")
        && ![
            "CONG TY",
            "CONGTY",
            "TNHH",
            "CO PHAN",
            "C0 PHAN",
            "CONG NGHE",
        ]
        .iter()
        .any(|hint| folded.contains(hint))
    {
        return false;
    }
    let letters = line.chars().filter(|ch| ch.is_alphabetic()).count();
    let trimmed =
        line.trim_matches(|ch: char| ch == '*' || ch == '-' || ch == ':' || ch.is_whitespace());
    letters >= 3
        && trimmed.chars().count() >= 3
        && trimmed.chars().count() <= 80
        && !line.contains('|')
        && !line.chars().any(|ch| {
            matches!(
                ch,
                '<' | '>' | '‹' | '›' | '{' | '}' | '[' | ']' | '~' | '^' | '@' | '#' | '=' | '\\'
            )
        })
}

fn collapse_spaces(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn current_year() -> i32 {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    1970 + (seconds / 31_556_952) as i32
}

fn build_iso_date(day: u32, month: u32, year: i32) -> Option<String> {
    let max_year = current_year() + 1;
    if !(1..=31).contains(&day) || !(1..=12).contains(&month) || !(1990..=max_year).contains(&year)
    {
        return None;
    }
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

/// Vietnamese long dates on e-invoices: `Ngày 06 tháng 12 năm 2021`, OCR
/// without diacritics (`Ngay 06 thang 12 nam 2021`), compact `11,022020`
/// after a `Ngày` label (MISA), and `dd mm yyyy` after `Ngày`.
fn find_long_date(lines: &[&str]) -> Option<String> {
    static FULL: OnceLock<Regex> = OnceLock::new();
    static COMPACT: OnceLock<Regex> = OnceLock::new();
    static UNLABELED: OnceLock<Regex> = OnceLock::new();
    static OCR_DAY_CO: OnceLock<Regex> = OnceLock::new();
    static OCR_ELEVEN: OnceLock<Regex> = OnceLock::new();
    let full = FULL.get_or_init(|| {
        // Start from "Ngày" (OCR variants "Ngiy", "Sgiy") followed by the
        // printed day, a word starting "th..." (tháng/thång/thkrr) and a short
        // year word (năm/nim/nåm). `CO`/`C0` is the common OCR reading of `06`.
        Regex::new(
            r"\b(?:NGAY|NG[AIUY]{2}|SGI[YV])\b\s*[:.,-]?\s*(\d{1,2}|CO|C0|O6|G6)\s*[:.,-]?\s*TH[A-Z]{1,4}\s*[:.,-]?\s*(\d{1,2})\s*[:.,-]?\s*[A-Z]{2,5}\s*[:.,-]?\s*(\d{4})\b",
        )
        .expect("static long date regex")
    });
    let compact = COMPACT.get_or_init(|| {
        Regex::new(r"\b(?:NGAY|NG[A-Z0-9]{0,3})\b\D{0,12}?(\d{1,2})\D{0,3}(\d{1,2})\D{0,3}(\d{4})")
            .expect("static compact date regex")
    });
    let unlabeled = UNLABELED.get_or_init(|| {
        // OCR often loses "Ngày" or "năm": "11 thång 02 2020".
        Regex::new(r"\b(\d{1,2})\s+THANG\s*[:.,-]?\s*(\d{1,2})\s+(?:[A-Z]{2,5}\s+)?(\d{4})\b")
            .expect("static unlabeled long date regex")
    });
    let ocr_day_co = OCR_DAY_CO.get_or_init(|| {
        Regex::new(
            r"\b(?:CO|C0|O6|G6)(\s*TH[A-Z]{1,4}\s*[:.,-]?\s*\d{1,2}\s+[A-Z]{2,5}\s*[:.,-]?\s*(?:19|20)\d{2}\b)",
        )
        .expect("static OCR day regex")
    });
    let ocr_eleven = OCR_ELEVEN.get_or_init(|| {
        Regex::new(r"\b(?:1\s*[LI]|[LI]\s*1)\s*(THANG\b)").expect("static OCR eleven regex")
    });
    let parse_day = |token: &str| -> Option<u32> {
        match token {
            "CO" | "C0" | "O6" | "G6" => Some(6),
            other => other.parse::<u32>().ok(),
        }
    };
    for line in lines {
        let folded = fold(line);
        let normalized = ocr_eleven.replace_all(&folded, "11 $1").into_owned();
        let normalized = ocr_day_co.replace_all(&normalized, "06 $1").into_owned();
        for regex in [full, compact, unlabeled] {
            for cap in regex.captures_iter(&normalized) {
                let (Some(day), Some(month), Some(year)) = (
                    cap.get(1).and_then(|m| parse_day(m.as_str())),
                    cap.get(2).and_then(|m| m.as_str().parse::<u32>().ok()),
                    cap.get(3).and_then(|m| m.as_str().parse::<i32>().ok()),
                ) else {
                    continue;
                };
                if let Some(date) = build_iso_date(day, month, year) {
                    return Some(date);
                }
            }
        }
    }
    None
}

fn find_date(lines: &[&str]) -> Option<String> {
    let re = Regex::new(r"(\d{1,2})\s*[/.\-]\s*(\d{1,2})\s*[/.\-]\s*(\d{2,4})").ok()?;
    let mut fallback = None;
    for line in lines {
        let folded = fold(line);
        for cap in re.captures_iter(line) {
            let day: u32 = cap[1].parse().ok()?;
            let month: u32 = cap[2].parse().ok()?;
            let mut year: i32 = cap[3].parse().ok()?;
            if year < 100 {
                year += 2000;
            }
            let Some(value) = build_iso_date(day, month, year) else {
                continue;
            };
            if folded.contains("NGAY") || folded.contains("DATE") {
                return Some(value);
            }
            if fallback.is_none() {
                fallback = Some(value);
            }
        }
    }
    if let Some(value) = find_long_date(lines) {
        return Some(value);
    }
    fallback
}

/// Parse a Vietnamese/English formatted number into the currency's minor
/// units. VND receipts have no decimals, so trailing 1–2 digit groups are
/// rounded; foreign currencies (USD/CNY) have 2 decimals, so a bare integer
/// means whole units (`10` → 1000 cents) and `10.50` → 1050 cents.
#[cfg(test)]
fn parse_number(raw: &str) -> Option<i64> {
    parse_number_for(raw, "VND")
}

fn parse_number_for(raw: &str, currency: &str) -> Option<i64> {
    let cleaned: String = raw
        .chars()
        .filter(|ch| ch.is_ascii_digit() || *ch == '.' || *ch == ',' || *ch == '-')
        .collect();
    let negative = cleaned.starts_with('-');
    let body = cleaned.trim_start_matches('-');
    if body.is_empty() {
        return None;
    }

    let last_sep = body.rfind(|ch| ch == '.' || ch == ',');
    let digits_after =
        last_sep.map(|idx| body[idx + 1..].chars().filter(char::is_ascii_digit).count());
    let sep_count = body.chars().filter(|ch| *ch == '.' || *ch == ',').count();

    let (integer_part, decimal_part) = match (last_sep, digits_after, sep_count) {
        (Some(_), Some(after), _) if after == 3 => (body.to_string(), String::new()),
        (Some(_), Some(1..=2), 1) => {
            let idx = body.rfind(|ch| ch == '.' || ch == ',').unwrap();
            (body[..idx].to_string(), body[idx + 1..].to_string())
        }
        (Some(_), Some(1..=2), _) if sep_count > 1 => {
            // e.g. 1.286,50 — the last separator is decimal.
            let idx = body.rfind(|ch| ch == '.' || ch == ',').unwrap();
            (body[..idx].to_string(), body[idx + 1..].to_string())
        }
        _ => (body.to_string(), String::new()),
    };

    let integer_digits: String = integer_part.chars().filter(char::is_ascii_digit).collect();
    if integer_digits.is_empty() {
        return None;
    }
    let mut value: i64 = integer_digits.parse().ok()?;
    let foreign = currency != "VND";
    if !decimal_part.is_empty() {
        let decimals: String = decimal_part.chars().filter(char::is_ascii_digit).collect();
        let cents: i64 = format!("{decimals:0<2}")[..2].parse().ok()?;
        value = value.saturating_mul(100).saturating_add(cents);
    } else if foreign {
        value = value.saturating_mul(100);
    }
    if negative {
        value = -value;
    }
    Some(value)
}

/// OCR sometimes puts a space around the thousands dot or reads the dot as a
/// bullet (`207 .900`, `207 • 900`) and separates groups (`207 900`). Join
/// those back together on total/VAT candidate lines before parsing numbers.
/// OCR sometimes turns zeros in amounts into punctuation/letters: the last
/// zero of `120.000` becomes `)` (`120.00)`, `1.200 00)`), or a thousands
/// group is read as `oml` (`1.320.oml`). Only rewrite an unmatched closing
/// paren right after a digit, so a real `(207.900)` amount is left alone.
fn fix_ocr_amount_punctuation(line: &str) -> String {
    static OML: OnceLock<Regex> = OnceLock::new();
    let mut out = String::with_capacity(line.len() + 4);
    let mut depth = 0usize;
    let mut previous_digit = false;
    for ch in line.chars() {
        match ch {
            '(' => {
                depth += 1;
                out.push(ch);
                previous_digit = false;
            }
            ')' if depth > 0 => {
                depth -= 1;
                out.push(ch);
                previous_digit = false;
            }
            ')' if previous_digit => out.push('0'),
            // "1.320.00@" — the final zero read as @ after a digit.
            '@' if previous_digit => {
                out.push('0');
                previous_digit = false;
            }
            _ => {
                out.push(ch);
                if !ch.is_whitespace() {
                    previous_digit = ch.is_ascii_digit();
                }
            }
        }
    }
    OML.get_or_init(|| Regex::new(r"(\d)[.,][oO0][mM][lL1I]\b").expect("static om l regex"))
        .replace_all(&out, "$1.000")
        .into_owned()
}

fn normalize_amount_spacing(line: &str) -> String {
    static SEP_GAP: OnceLock<Regex> = OnceLock::new();
    static BULLET: OnceLock<Regex> = OnceLock::new();
    static GROUP_GAP: OnceLock<Regex> = OnceLock::new();
    let fixed = fix_ocr_amount_punctuation(line);
    let separated = SEP_GAP
        .get_or_init(|| Regex::new(r"(\d)\s*([.,])\s*(\d)").expect("static separator regex"))
        .replace_all(&fixed, "$1$2$3")
        .into_owned();
    let dotted = BULLET
        .get_or_init(|| Regex::new(r"(\d)\s*[•·*]\s*(\d)").expect("static bullet regex"))
        .replace_all(&separated, "$1.$2")
        .into_owned();
    GROUP_GAP
        .get_or_init(|| Regex::new(r"(\d)\s+(\d{3})([^\d.,]|$)").expect("static group regex"))
        .replace_all(&dotted, "$1.$2$3")
        .into_owned()
}

fn numbers_in(line: &str, currency: &str) -> Vec<i64> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"-?\d[\d.,]*\d|-?\d").expect("static number regex"));
    re.find_iter(line)
        .filter(|found| is_plausible_money_token(found.as_str(), currency))
        .filter_map(|found| parse_number_for(found.as_str(), currency))
        .collect()
}

fn numbers_in_amount_line(line: &str, currency: &str) -> Vec<i64> {
    numbers_in(
        &normalize_amount_spacing(&normalize_ocr_zeros(line)),
        currency,
    )
}

/// Reject tokens that only look like amounts: phone/tax/invoice codes with a
/// leading zero, long ungrouped codes (`111800005`), and mangled group shapes
/// such as `0909.7979.01`, `0909.7979` or `60,0001`. Real receipts print
/// thousands groups of three digits (`.`/`,`), optionally with 1–2 decimals;
/// OCR occasionally loses one separator so a 4-digit first group is tolerated.
fn is_plausible_money_token(raw: &str, _currency: &str) -> bool {
    let raw = raw.trim_end_matches(['.', ',']);
    let body = raw.trim_start_matches(['-', '+']);
    if body.is_empty() {
        return false;
    }
    let digits = digits_only(body);
    if digits.is_empty() {
        return false;
    }
    let int_part = body.split(['.', ',']).next().unwrap_or(body);
    let int_digits = digits_only(int_part);
    // Money never starts with a leading zero (`0909.7979.01`, `0933.216.246`,
    // `012.000`); those are phone, invoice or tax codes.
    if int_digits.len() > 1 && int_digits.starts_with('0') {
        return false;
    }
    if !body.contains(['.', ',']) {
        // Without separators a 9+ digit number is a code (invoice/tax/phone),
        // not a printed price; ungrouped VND prices are shorter (`40000`).
        return digits.len() <= 8;
    }
    let groups: Vec<&str> = body.split(['.', ',']).collect();
    if groups
        .iter()
        .any(|group| group.is_empty() || !group.chars().all(|ch| ch.is_ascii_digit()))
    {
        return false;
    }
    let last_len = groups.last().map_or(0, |group| group.len());
    if last_len == 3 {
        groups[1..].iter().all(|group| group.len() == 3)
    } else if (1..=2).contains(&last_len) && groups.len() >= 2 {
        groups[0].len() <= 4
            && groups[1..groups.len() - 1]
                .iter()
                .all(|group| group.len() == 3)
    } else {
        false
    }
}

fn digits_only(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

/// A phone/contact number rather than money: Vietnamese numbers start with 0
/// (`0909.7979.01`, `0933.216.246`, `0911586768`, `024 3795 9595`),
/// international ones with `+84`, hotlines with `1900`/`1800`.
fn looks_like_phone_number(raw: &str) -> bool {
    let trimmed = raw.trim();
    let digits = digits_only(trimmed);
    let len = digits.len();
    if digits.starts_with('0') && (9..=11).contains(&len) {
        return true;
    }
    if trimmed.contains('+') && digits.starts_with("84") && (10..=12).contains(&len) {
        return true;
    }
    (trimmed.starts_with("1900") || trimmed.starts_with("1800")) && (8..=11).contains(&len)
}

/// A line holding only a phone number or a `-`/`/`/`,`-separated list of
/// phone numbers (no words): `0909.7979.01 - 0933.216.246`, `0911586768`.
fn is_bare_phone_line(line: &str) -> bool {
    if !line.chars().any(|ch| ch.is_ascii_digit()) || line.chars().any(|ch| ch.is_alphabetic()) {
        return false;
    }
    let segments: Vec<&str> = line
        .split(|ch| matches!(ch, '-' | '/' | ',' | ';' | '|' | '&'))
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
        .collect();
    if segments.is_empty() {
        return false;
    }
    if segments.len() > 1
        && segments
            .iter()
            .all(|segment| looks_like_phone_number(segment))
    {
        return true;
    }
    looks_like_phone_number(line)
}

fn contains_word_label(folded: &str, label: &str) -> bool {
    let mut from = 0usize;
    while let Some(relative) = folded[from..].find(label) {
        let start = from + relative;
        let end = start + label.len();
        let before_ok = folded[..start]
            .chars()
            .next_back()
            .map_or(true, |ch| !ch.is_alphanumeric());
        let after_ok = folded[end..]
            .chars()
            .next()
            .map_or(true, |ch| !ch.is_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        from = end;
    }
    false
}

/// True when a line carries a phone/contact label or a phone-like digit run
/// (`ĐT:` mangled to `OT:`, `Tel: (024) 3795 9595`, `Hotline 1900 1234`, ...).
fn line_has_phone_like_digits(line: &str) -> bool {
    let mut runs: Vec<String> = Vec::new();
    let mut current = String::new();
    for ch in line.chars() {
        if ch.is_alphabetic() {
            if !current.trim().is_empty() {
                runs.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
        } else {
            current.push(ch);
        }
    }
    if !current.trim().is_empty() {
        runs.push(current);
    }
    runs.iter().any(|run| {
        if looks_like_phone_number(run) {
            return true;
        }
        let pieces: Vec<&str> = run
            .split(|ch| matches!(ch, '-' | '/' | ',' | ';' | '|' | '&'))
            .map(str::trim)
            .filter(|piece| !piece.is_empty())
            .collect();
        pieces.len() > 1 && pieces.iter().all(|piece| looks_like_phone_number(piece))
    })
}

/// Contact/metadata lines (`ĐT`, `SDT`, `Tel`, `Hotline`, `Wifi`, `Email`...)
/// must never become items, totals or VAT. Short labels such as `OT`/`DT`
/// (OCR misreads of `ĐT`) only count with a delimiter or phone digits so
/// product names like `Ớt`/`Ốt` still parse after deaccenting.
fn looks_like_contact_line(folded: &str, line: &str) -> bool {
    if is_bare_phone_line(line) {
        return true;
    }
    const STRONG_LABELS: [&str; 20] = [
        "DIEN THOAI",
        "SO DIEN THOAI",
        "SDT",
        "SO DT",
        "TEL",
        "TELEPHONE",
        "PHONE",
        "HOTLINE",
        "FAX",
        "MOBILE",
        "DI DONG",
        "LIEN HE",
        "WIFI",
        "PASS WIFI",
        "MAT KHAU",
        "DIA CHI",
        "EMAIL",
        "WEBSITE",
        "FACEBOOK",
        "FANPAGE",
    ];
    if STRONG_LABELS
        .iter()
        .any(|label| contains_word_label(folded, label))
    {
        return true;
    }
    let trimmed = folded.trim_start_matches(|ch: char| !ch.is_alphanumeric());
    const SHORT_LABELS: [&str; 6] = ["DT", "OT", "DC", "D/C", "PASS", "DD"];
    for label in SHORT_LABELS {
        let Some(rest) = trimmed.strip_prefix(label) else {
            continue;
        };
        if rest.is_empty() {
            return true;
        }
        let Some(first) = rest.chars().next() else {
            continue;
        };
        if first.is_alphanumeric() {
            continue;
        }
        if matches!(first, ':' | '.' | '#' | '-' | '/' | '|' | '(')
            || line_has_phone_like_digits(line)
            || matches!(label, "DC" | "D/C")
        {
            return true;
        }
    }
    false
}

fn total_range(currency: &str) -> std::ops::RangeInclusive<i64> {
    if currency == "VND" {
        1_000..=100_000_000_000
    } else {
        1..=10_000_000_000
    }
}

/// A line holding only an amount (optionally with a currency suffix), e.g.
/// `207.900` or `(207.900đ)`. Used for totals printed under their label so a
/// following receipt code or rounded-cash line is not mistaken for the total.
/// Phone-like or malformed number shapes do not qualify.
fn looks_like_amount_line(line: &str) -> bool {
    let normalized = normalize_amount_spacing(&normalize_ocr_zeros(line));
    let folded = fold(&normalized);
    let trimmed = folded.trim();
    let mut body = trimmed
        .trim_start_matches('(')
        .trim_end_matches(')')
        .trim()
        .trim_start_matches(['$', '¥', '₫'])
        .trim();
    for suffix in ["VND", "USD", "CNY", "DONG", "DD", "D"] {
        if body.ends_with(suffix) {
            body = body[..body.len() - suffix.len()].trim_end();
            break;
        }
    }
    let core = body.trim_start_matches('(').trim_end_matches(')').trim();
    if core.is_empty() || !core.chars().any(|ch| ch.is_ascii_digit()) {
        return false;
    }
    let allowed = core.chars().all(|ch| {
        ch.is_ascii_digit()
            || matches!(
                ch,
                '.' | ',' | '-' | '+' | '(' | ')' | '$' | '¥' | '₫' | ' ' | '\t'
            )
    });
    allowed && is_plausible_money_token(core, "VND")
}

fn total_candidate(lines: &[&str], currency: &str) -> Option<(i64, i32)> {
    let mut best: Option<(i32, i64)> = None;
    let range = total_range(currency);
    for (index, raw_line) in lines.iter().enumerate() {
        let folded = collapse_spaces(&fold(raw_line));
        if looks_like_contact_line(&folded, raw_line) {
            continue;
        }
        let Some(priority) = total_priority(&folded) else {
            continue;
        };
        // "1.4 Tổng tiền vé (1.1+1.2+1.3):" — drop the section number so its
        // digits cannot be read as a (too small) amount.
        let line = strip_section_prefix(raw_line);
        let mut value = numbers_in_amount_line(line, currency)
            .into_iter()
            .filter(|value| range.contains(value))
            .max();
        if value.is_none() && (folded.contains("PAID") || folded.contains("TOTAL")) {
            // English e-invoice labels sometimes sit *below* their amount:
            // "4,700.000 VND" then "(Equivalent amount paid)".
            if let Some(prev) = index.checked_sub(1).and_then(|i| lines.get(i)) {
                let prev = strip_section_prefix(prev);
                if !looks_like_contact_line(&collapse_spaces(&fold(prev)), prev)
                    && looks_like_amount_line(prev)
                {
                    value = numbers_in_amount_line(prev, currency)
                        .into_iter()
                        .filter(|value| range.contains(value))
                        .max();
                }
            }
        }
        if value.is_none() {
            // The amount may be printed on the line below the label
            // ("Tổng tiền vé\n4.700.000"), even when the label line has
            // out-of-range section/quantity digits. Skip phone/contact rows.
            if let Some(next) = lines.get(index + 1) {
                let next = strip_section_prefix(next);
                if !looks_like_contact_line(&collapse_spaces(&fold(next)), next)
                    && looks_like_amount_line(next)
                {
                    value = numbers_in_amount_line(next, currency)
                        .into_iter()
                        .filter(|value| range.contains(value))
                        .max();
                }
            }
        }
        let Some(value) = value else {
            continue;
        };
        if value == 0 && priority < 90 {
            continue;
        }
        let replace = match best {
            None => true,
            Some((best_priority, best_value)) => {
                priority > best_priority || (priority == best_priority && value > best_value)
            }
        };
        if replace {
            best = Some((priority, value));
        }
    }
    best.map(|(priority, value)| (value, priority))
}

fn find_total(lines: &[&str], currency: &str) -> Option<i64> {
    total_candidate(lines, currency).map(|(value, _)| value)
}

/// Match total labels tolerating the character swaps Windows OCR makes when
/// Vietnamese diacritics are missing: `Tổng` often arrives as `T6nq`, `T0ng`
/// or `T ng`, and `toán` as `t0an`.
fn total_priority(folded: &str) -> Option<i32> {
    static PATTERNS: OnceLock<Vec<(Regex, i32)>> = OnceLock::new();
    static DENY: OnceLock<Vec<Regex>> = OnceLock::new();
    // `Tdng` is a common Windows OCR misread of `Tổng` (o -> d).
    let tong = r"T\s*[O0Q6E8BAD]*\s*[NA][GQ]";
    let patterns = PATTERNS.get_or_init(|| {
        [
            (
                format!(
                    r"{tong}\s*C[O0Q6E8BA]*\s*[NA][GQ]\s*S\s*[O0Q6]?\s*TI[O0Q6E8B]N\s*(?:PHA[I1]?\s*)?THANH\s*T[O0Q6E8B]AN"
                ),
                100,
            ),
            (format!(r"{tong}\s*C[O0Q6E8BA]*\s*[NA][GQ]"), 100),
            (r"GRAND\s*TOTAL".to_string(), 100),
            (
                format!(r"{tong}\s*S[O0Q6]?\s*TI[O0Q6E8B]N\s*(?:PHA[I1]?\s*)?THANH\s*T[O0Q6E8B]AN"),
                99,
            ),
            (
                format!(r"{tong}\s*TI[O0Q6E8B]N\s*(?:PHA[I1]?\s*)?THANH\s*T[O0Q6E8B]AN"),
                98,
            ),
            (
                format!(r"{tong}\s*THANH\s*T[O0Q6E8B]AN"),
                96,
            ),
            (
                format!(r"{tong}\s*TI[O0Q6E8B]N"),
                92,
            ),
            (
                r"(?:EQUI[A-Z]*\s*)?(?:A?L?E?N?T\s+)?AMOUNT\s+PAID".to_string(),
                94,
            ),
            (
                r"TOTAL\s*(?:AMOUNT|PAYMENT|PAYABLE|DUE|PAID|TO\s*PAY)".to_string(),
                94,
            ),
            (
                r"(?:AMOUNT|BALANCE)\s+DUE|AMOUNT\s+TO\s+PAY".to_string(),
                94,
            ),
            // "Tổng ... thanh toán" as small screenshots OCR it: the last word
            // arrives as JOIN/TOIN (`thanh toán` -> `thxh join`, `toin`).
            (r"\b(?:JOIN|IOIN)\b".to_string(), 96),
            (r"\bTOIN\b".to_string(), 95),
            (r"\b(?:UEN|TIEN|TLEN)\s+TO[AI]N\b".to_string(), 96),
            (r"TIEN\s*KHACH\s*,?\s*TRA".to_string(), 88),
            (r"THANH\s*T[O0Q6E8BA]{1,3}N?".to_string(), 84),
            (tong.to_string(), 76),
            (r"TOTAL".to_string(), 72),
            (r"THANH\s*TI[O0Q6E8B]N".to_string(), 60),
        ]
        .into_iter()
        .map(|(pattern, priority)| (Regex::new(&pattern).expect("static total regex"), priority))
        .collect()
    });
    let deny = DENY.get_or_init(|| {
        [
            format!(r"{tong}\s*SL"),
            format!(r"{tong}\s*S[O0Q6]\s*LU"),
            format!(r"{tong}\s*M[O0Q6]N"),
            format!(r"{tong}\s*C[O0Q6E8BA]*\s*[NA][GQ]\s*TY"),
        ]
        .iter()
        .map(|pattern| Regex::new(pattern).expect("static deny regex"))
        .collect()
    });
    if deny.iter().any(|regex| regex.is_match(folded))
        || folded.contains("PHIEU THANH TOAN")
        || folded.contains("PHIEU TINH TIEN")
        || folded.contains("HOA DON THANH TOAN")
    {
        return None;
    }
    patterns
        .iter()
        .filter(|(regex, _)| regex.is_match(folded))
        .map(|(_, priority)| *priority)
        .max()
}

/// Drop a leading invoice section number (`1.4 `, `2.1. `, `III. `) — its
/// digits are not amounts or quantities.
fn strip_section_prefix(line: &str) -> &str {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        // Only short dotted groups like `1.4`, `2.1.3` — never thousands
        // amounts such as `4.700.000 VND`.
        Regex::new(r"^\s*(?:\d{1,2}(?:\.\d{1,2}){1,3}[.)]?|\d{1,2}[.)]|[IVXLC]{1,4}[.)])\s+")
            .expect("static section prefix regex")
    });
    match re.find(line) {
        Some(found) => &line[found.end()..],
        None => line,
    }
}

/// Remove printed tax rates (`10%`, `8 %`) so their digits are not read as an
/// amount.
fn strip_percent_tokens(line: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\d+(?:[.,]\d+)?\s*%").expect("static percent regex"))
        .replace_all(line, " ")
        .into_owned()
}

/// VAT label as printed (`GTGT`, `VAT`) or as Windows OCR often mangles it
/// (`GIGT`, `GIGI`, `GTG1`).
fn looks_like_vat_label(folded: &str) -> bool {
    ["VAT", "GTGT", "GIGT", "GIGI", "GTG1", "G1GT"]
        .iter()
        .any(|needle| folded.contains(needle))
        || (folded.contains("THUE") && folded.contains("GT"))
}

fn vat_is_exempt(text: &str) -> bool {
    static EXEMPT: OnceLock<Regex> = OnceLock::new();
    for line in text.lines() {
        let folded = fold(line);
        if !looks_like_vat_label(&folded) && !folded.contains("THUE SUAT") {
            continue;
        }
        if folded.contains("KCT")
            || folded.contains("KHONG CHIU THUE")
            || folded.contains("MIEN THUE")
            || folded.contains("EXEMPT")
            || EXEMPT
                .get_or_init(|| Regex::new(r"\bX\s*%").expect("static exempt regex"))
                .is_match(&folded)
        {
            return true;
        }
    }
    false
}

fn find_vat(lines: &[&str], total: Option<i64>, currency: &str) -> Option<i64> {
    let candidate = find_vat_candidate(lines, currency);
    // VAT is only meaningful relative to a known total; without one the label
    // may sit on a line full of order codes, so report nothing instead of a
    // guessed amount that would leak into the VAT report.
    match (candidate, total) {
        (Some(vat), Some(total)) if vat > 0 && vat <= total => Some(vat),
        _ => None,
    }
}

pub(crate) fn find_vat_candidate(lines: &[&str], currency: &str) -> Option<i64> {
    let mut candidate = None;
    for (index, line) in lines.iter().enumerate() {
        let folded = collapse_spaces(&fold(line));
        if looks_like_contact_line(&folded, line) {
            continue;
        }
        if !looks_like_vat_label(&folded) {
            continue;
        }
        // A table column such as "1 14.000 (VAT: 14.000" is an item price,
        // not the VAT amount of the whole receipt.
        if folded.contains("(VAT") || folded.contains("(GTGT") {
            continue;
        }
        let cleaned = strip_section_prefix(line);
        let without_rates = strip_percent_tokens(cleaned);
        // "VAT 10%" / "Thuế suất GTGT: 10% | Tiền thuế GTGT: 120.000": the
        // rate is stripped above, leaving only the VAT amount if printed.
        let value = numbers_in_amount_line(&without_rates, currency)
            .into_iter()
            .filter(|value| *value > 0)
            .find(|value| !(value.to_string().len() <= 2 && *value <= 20));
        if let Some(value) = value {
            candidate = Some(value);
            continue;
        }
        // "VAT 10%" is a rate; don't steal the total from the next line.
        if folded.contains('%') {
            continue;
        }
        if let Some(next) = lines.get(index + 1) {
            let next_folded = fold(next);
            if next_folded.contains("TONG")
                || next_folded.contains("THANH TOAN")
                || next_folded.contains("TIEN HANG")
                || next_folded.contains("TOTAL")
            {
                continue;
            }
            let next_cleaned = strip_section_prefix(next);
            let next_without_rates = strip_percent_tokens(next_cleaned);
            if let Some(value) = numbers_in_amount_line(&next_without_rates, currency)
                .into_iter()
                .find(|value| *value > 0)
            {
                candidate = Some(value);
            }
        }
    }
    candidate
}

fn find_invoice_number(lines: &[&str]) -> Option<String> {
    let re = Regex::new(
        r"(?:SO HOA DON|SO HD|SO CT|SO PHIEU|SO KY HIEU|INVOICE|BILL NO|\bS[EO0Q6]\s*[:#]?\s*)\s*[:#]?\s*([A-Z0-9][A-Z0-9./-]{3,})",
    )
    .ok()?;
    // "Số CT:" on Bách Hóa Xanh receipts can arrive as "CT, OV..." at the
    // start of its own line.
    let ct_re = Regex::new(r"^C[TO]\s*[,.:#-]?\s*([A-Z0-9][A-Z0-9./-]{5,})").ok()?;
    let date_like = Regex::new(r"^\d{1,2}[/.-]\d{1,2}[/.-]\d{2,4}$").ok()?;
    let standalone = Regex::new(r"^\s*(\d{7,8})\s*$").ok()?;
    // MISA/other e-invoices print the invoice number right after the year on
    // the date line: "11 tháng 02 năm 2020   0003693".
    let after_year = Regex::new(r"\b(?:19|20)\d{2}\s+(\d{7,8})\b").ok()?;
    for (index, line) in lines.iter().take(16).enumerate() {
        let folded = fold(line);
        // Tax codes and phone numbers are not invoice numbers.
        if folded.contains("MST")
            || folded.contains("MA SO THUE")
            || looks_like_contact_line(&collapse_spaces(&folded), line)
            || folded.contains("SDT")
            || folded.contains("TEL")
        {
            continue;
        }
        let mut candidates = Vec::new();
        for cap in re.captures_iter(&folded) {
            candidates.push(cap[1].to_string());
        }
        // "Số:" printed alone on a line with the number right below it.
        if candidates.is_empty() {
            let label_only = folded.trim().trim_end_matches([':', '#', '.']).trim();
            if matches!(label_only, "SO" | "SE" | "S6" | "SO HOA DON" | "SO HD") {
                if let Some(next) = lines.get(index + 1) {
                    if let Some(cap) = standalone.captures(next) {
                        candidates.push(cap[1].to_string());
                    }
                }
            }
        }
        if let Some(cap) = ct_re.captures(&folded) {
            candidates.push(cap[1].to_string());
        }
        if let Some(cap) = after_year.captures(&folded) {
            candidates.push(cap[1].to_string());
        }
        for candidate in candidates {
            let token = candidate.trim_matches(|ch: char| ch == '.' || ch == '/' || ch == '-');
            if token.chars().filter(char::is_ascii_digit).count() >= 4 && !date_like.is_match(token)
            {
                return Some(token.to_string());
            }
        }
    }
    // Some receipts print the code without a readable "Số CT:" label, e.g.
    // Windows OCR returns just "OV2C1864612656949" near the top. Accept a
    // standalone code with both letters and digits (not a phone/MST number).
    for line in lines.iter().take(10) {
        let folded = fold(line);
        if looks_like_contact_line(&collapse_spaces(&folded), line) {
            continue;
        }
        for token in folded.split_whitespace() {
            let token =
                token.trim_matches(|ch: char| ch == '.' || ch == '/' || ch == '-' || ch == ',');
            if token.len() < 8 || date_like.is_match(token) {
                continue;
            }
            if !token
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '/' || ch == '.')
            {
                continue;
            }
            let digits = token.chars().filter(char::is_ascii_digit).count();
            let letters = token.chars().filter(|ch| ch.is_ascii_alphabetic()).count();
            if digits >= 5 && letters >= 2 {
                return Some(token.to_string());
            }
        }
    }
    // E-invoices often print only the numeric number: "Số: 1136373" (handled
    // above) or a bare 7-8 digit number right under "Ký hiệu"/"Số". Search the
    // header area only so totals/amounts lower down are never taken.
    for line in lines.iter().take(8) {
        let folded = fold(line);
        if folded.contains("MST")
            || folded.contains("MA SO THUE")
            || looks_like_contact_line(&collapse_spaces(&folded), line)
            || folded.contains("SDT")
            || folded.contains("TEL")
        {
            continue;
        }
        if let Some(cap) = standalone.captures(line) {
            return Some(cap[1].to_string());
        }
    }
    None
}

fn is_item_header(folded: &str) -> bool {
    let item_word = folded.contains("BANG HOA")
        || folded.contains("DICH VU")
        || folded.contains("DICH VY")
        || folded.contains("DICH V")
        || folded.contains("TEN BANG")
        || folded.contains("HANG HOA")
        || folded.contains("MAT HANG")
        || folded.contains("MET HANG")
        || folded.contains("MOT HANG")
        || folded.contains("TEN HANG")
        || folded.contains("SAN PHAM")
        || folded.contains("HANG DON");
    let bare_gia = folded
        .split_whitespace()
        .any(|word| word.trim_matches(|ch: char| !ch.is_alphanumeric()) == "GIA");
    let price_col = folded.contains("DON GIA")
        || folded.contains("DN GIA")
        || folded.contains("DN GII")
        || folded.contains("DON GII")
        || folded.contains("THANH TIEN")
        || folded.contains("T.TIEN")
        || folded.contains("T TIEN")
        || folded.contains("TBANB TIA")
        || bare_gia;
    let unit_col = folded.contains("DON VI")
        || folded.contains("DN VI")
        || folded.contains("DVI TINH")
        || folded.contains("D.V.T")
        || folded.contains("DVT")
        || folded.contains("SO LUONG")
        || folded.contains("SO LUGNG")
        || folded.contains("SL");
    (item_word && (price_col || unit_col))
        || (unit_col && price_col)
        || (folded.contains("STT")
            && (price_col || folded.contains("GIA"))
            && (unit_col || folded.contains("TEN")))
}

/// "Cộng tiền hàng" (subtotal) as OCR mangles it: `Cöre tién Iting`,
/// `Céng tiki hing`, `C+ng tiki hing`. Must not be mistaken for a total or
/// for an item row.
fn looks_like_subtotal_label(folded: &str) -> bool {
    static OCR: OnceLock<Regex> = OnceLock::new();
    static BARE: OnceLock<Regex> = OnceLock::new();
    if folded.contains("CONG TIEN HANG")
        || folded.contains("CONG TIEN")
        || folded.contains("TIEN HANG")
    {
        return true;
    }
    if OCR
        .get_or_init(|| {
            Regex::new(r"^C\S{0,4}\s+(?:TIEN|TIKI|TI[&']|TIE|TIN|T&N|TIAN)\b")
                .expect("static subtotal regex")
        })
        .is_match(folded)
    {
        return true;
    }
    // "Tiền hàng" printed without "Cộng", read as `Tian 95.000` or
    // `TÆn hang: 95.000` by Windows OCR. Require the label to end (or be
    // followed by a number) so the column header `Tên hàng hóa, dịch vụ` is
    // not mistaken for a subtotal row.
    BARE.get_or_init(|| {
        Regex::new(r"^(?:TIAN|TIEN|TEN|TÆN)(?:\s+HANG)?\s*[:.=-]?\s*(?:\d|$)")
            .expect("static bare subtotal regex")
    })
    .is_match(folded)
}

/// Look for the printed subtotal (`Cộng tiền hàng`) and its amount, which may
/// sit on the same line or on the line below.
pub(crate) fn find_subtotal(lines: &[&str], currency: &str) -> Option<(i64, i32)> {
    let range = total_range(currency);
    let mut best: Option<(i64, i32)> = None;
    for (index, raw_line) in lines.iter().enumerate() {
        let folded = collapse_spaces(&fold(raw_line));
        if !looks_like_subtotal_label(&folded) {
            continue;
        }
        let line = strip_section_prefix(raw_line);
        let mut value = numbers_in_amount_line(line, currency)
            .into_iter()
            .filter(|value| range.contains(value))
            .max();
        if value.is_none() {
            if let Some(next) = lines.get(index + 1) {
                let next = strip_section_prefix(next);
                if !looks_like_contact_line(&collapse_spaces(&fold(next)), next)
                    && looks_like_amount_line(next)
                {
                    value = numbers_in_amount_line(next, currency)
                        .into_iter()
                        .filter(|value| range.contains(value))
                        .max();
                }
            }
        }
        if let Some(value) = value {
            let rank = if folded.contains("HANG") { 100 } else { 90 };
            if best.map_or(true, |(best_value, best_rank)| {
                rank > best_rank || (rank == best_rank && value > best_value)
            }) {
                best = Some((value, rank));
            }
        }
    }
    best
}

/// Discount rows (`Giảm giá`, `Giảm 10%: 10.000`, `Tiết kiệm`, `Chiết khấu`)
/// end the item table and must never be parsed as an item.
fn looks_like_discount_label(folded: &str) -> bool {
    [
        "TIET KIEM",
        "GIAM GIA",
        "CHIET KHAU",
        "KHUYEN MAI",
        "DISCOUNT",
        "SAVING",
    ]
    .iter()
    .any(|needle| folded.contains(needle))
        || folded.starts_with("GIAM ")
}

fn is_item_end(folded: &str, line: &str, currency: &str) -> bool {
    if total_priority(folded).is_some()
        || looks_like_subtotal_label(folded)
        || looks_like_discount_label(folded)
    {
        return true;
    }
    if folded.contains("(VAT") {
        // Bách Hóa Xanh prints `(VAT)` as a price-column label on every item
        // row; it is not a receipt-level VAT summary.
        return false;
    }
    const HARD_END_HINTS: [&str; 26] = [
        "TONG",
        "TOTAL",
        "THANH TOAN",
        "TIEN KHACH",
        "KHACH DUA",
        "KHACH TRA",
        "TIEN THUA",
        "TIEN THOI",
        "THOI LAI",
        "TIEN MAT",
        "TIEN CA THE",
        "LAM TRON",
        "TIET KIEM",
        "KHACH",
        "VAT",
        "THUE",
        "GTGT",
        "GIAM GIA",
        "CHIET KHAU",
        "TIEN HANG",
        "SO DU",
        "NGAY",
        "DATE",
        "CAM ON",
        "HEN GAP",
        "SO TIEN",
    ];
    if HARD_END_HINTS.iter().any(|hint| folded.contains(hint)) {
        return true;
    }
    // "Hóa đơn điện tử" is also a product name in e-invoice tables, e.g.
    // "Cung cấp hóa đơn điện tử HTInvoice 1000 số | Gói | 1 | 1.200.000 |
    // 1.200.000". Only end the item table on such a word when the line carries
    // no money (a title/footer), never on a priced row.
    const DOC_END_HINTS: [&str; 7] = [
        "HOA DON", "PHIEU", "INVOICE", "BILL NO", "POWERED", "WWW.", "HTTP",
    ];
    if DOC_END_HINTS.iter().any(|hint| folded.contains(hint)) {
        let range = total_range(currency);
        let has_money = numbers_in_amount_line(line, currency)
            .into_iter()
            .any(|value| value > 0 && range.contains(&value));
        return !has_money;
    }
    false
}

/// A date/invoice-number row that Windows OCR mangles without diacritics
/// (`Ngiy 12 nim 2021`, `at: thå'tg 02 2020 0003693`, `02 nh 2020 0003693`).
fn looks_like_invoice_date_line(folded: &str) -> bool {
    static YEAR: OnceLock<Regex> = OnceLock::new();
    static YEAR_AND_NUMBER: OnceLock<Regex> = OnceLock::new();
    let has_year = YEAR
        .get_or_init(|| Regex::new(r"\b(?:19|20)\d{2}\b").expect("static year regex"))
        .is_match(folded);
    if !has_year {
        return false;
    }
    if [
        "THANG", "THA'", "THARG", "THAG", "NGAY", "NGIY", "SGIY", "SGAY", "NAM", "NIM",
    ]
    .iter()
    .any(|hint| folded.contains(hint))
    {
        return true;
    }
    YEAR_AND_NUMBER
        .get_or_init(|| {
            Regex::new(r"\b(?:19|20)\d{2}\b.*\b\d{7,8}\b").expect("static year number regex")
        })
        .is_match(folded)
}

fn is_item_noise(folded: &str, line: &str) -> bool {
    if looks_like_contact_line(folded, line) {
        return true;
    }
    if date_like_re().is_match(folded) || time_like_re().is_match(line) {
        return true;
    }
    if looks_like_invoice_date_line(folded) {
        return true;
    }
    if total_priority(folded).is_some()
        || looks_like_subtotal_label(folded)
        || looks_like_discount_label(folded)
    {
        return true;
    }
    if looks_like_vat_label(folded)
        && !folded.contains("(VAT")
        && !folded.contains("(VA")
        && !folded.contains("(GTGT")
    {
        return true;
    }
    if [
        "CONG TY",
        "CONGTY",
        "CO PHAN",
        "CO PIIAN",
        "TNHH",
        "TSHH",
        "ACB",
        "NGAN HANG",
        "CHI NHANH",
        "TAI KHOAN",
        "HOTLINE",
        "WEBSITE",
        "HTTP",
        "WWW.",
        "EMAIL",
        "GIA TRI GIA TANG",
        "KY HIEU",
        "MAU SO",
        "INVOICE NO",
        "HOA DON SO",
        "MA THUE",
    ]
    .iter()
    .any(|needle| folded.contains(needle))
    {
        return true;
    }
    if folded.contains("HOA DON")
        && !folded.contains("HTINVOICE")
        && !folded.contains("CUNG CAP")
        && !line.contains('|')
    {
        return true;
    }
    // A 9+ digit code starting with 0 is a tax/phone code, not an item price.
    if line.split_whitespace().any(|token| {
        let token = token.trim_matches(|ch: char| !ch.is_ascii_alphanumeric());
        token.len() >= 9 && token.starts_with('0') && token.chars().all(|ch| ch.is_ascii_digit())
    }) {
        return true;
    }
    let trimmed = folded.trim();
    const NOISE_STARTS: [&str; 19] = [
        "DC",
        "DT",
        "DIEN THOAI",
        "HOTLINE",
        "SOT",
        "SO DT",
        "SDT",
        "STK",
        "MST",
        "MA SO THUE",
        "MA SO THUE:",
        "EMAIL",
        "WEBSITE",
        "TEL",
        "FAX",
        "PASS",
        "WIFI",
        "SO :",
        "SO:",
    ];
    NOISE_STARTS.iter().any(|prefix| {
        trimmed == *prefix
            || trimmed
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with([' ', ':', '.', '-', '/']))
    })
}

fn date_like_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"\d{1,2}\s*[/-]\s*\d{1,2}\s*[/-]\s*\d{2,4}|\b(?:NGAY\s+)?\d{1,2}\s+THANG\s+\d{1,2}\s+NAM\s+\d{4}\b",
        )
        .expect("item date regex")
    })
}

fn time_like_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b\d{1,2}\s*:\s*\d{2}\b").expect("item time regex"))
}

/// Count/weight units printed directly after a quantity (glued or spaced):
/// `1,500 kg`, `500g`, `2 chai`, `1 l`. A number followed by one of these is a
/// quantity even when its value falls in the VND money range (`1,500` would
/// otherwise be read as 1.500 đồng and steal a price column).
fn quantity_unit_after(text: &str) -> bool {
    let rest = text.trim_start();
    let run: String = rest
        .chars()
        .take_while(|ch| ch.is_alphabetic())
        .take(8)
        .collect();
    if run.is_empty() {
        return false;
    }
    is_quantity_unit(&fold(&run))
}

/// Same for unit-before-quantity table columns (`... | kg | 1,500 | 500.000`).
/// Requires a column delimiter right before the unit: a unit word inside the
/// product name (`trà xanh ly 60,000 60,000`) must not hide its unit price.
fn quantity_unit_before(text: &str) -> bool {
    if !text.trim_end().ends_with(['|', ';']) {
        return false;
    }
    let trimmed = text.trim_end().trim_end_matches(['|', ';']).trim_end();
    let Some(start) = trimmed
        .char_indices()
        .rev()
        .take_while(|(_, ch)| ch.is_alphabetic())
        .map(|(index, _)| index)
        .last()
    else {
        return false;
    };
    // `1,500kg 500.000`: the unit belongs to the number before it, it is not
    // a unit column introducing `500.000`.
    if start > 0
        && trimmed[..start]
            .chars()
            .next_back()
            .is_some_and(|ch| ch.is_alphanumeric())
    {
        return false;
    }
    let run = &trimmed[start..];
    run.chars().count() <= 8 && is_quantity_unit(&fold(run))
}

fn is_quantity_unit(folded: &str) -> bool {
    const UNITS: &[&str] = &[
        "KG", "G", "GR", "GAM", "GRAM", "ML", "L", "LIT", "CHAI", "GOI", "HOP", "CAI", "CHIEC",
        "PHAN", "SUAT", "LY", "BO", "QUA", "CU", "TUI", "BAO", "THUNG", "VI", "VIEN", "MIENG",
        "ONG", "XO", "BICH", "HU", "LOC", "CON", "CAY", "SET", "PCS", "BOX", "PACK", "CAN", "KHAY",
        "HOM", "COMBO", "DIA", "TO", "BAT",
    ];
    let singular = folded.strip_suffix('S').unwrap_or(folded);
    UNITS
        .iter()
        .any(|unit| *unit == folded || *unit == singular)
}

fn is_currency_suffix(folded: &str) -> bool {
    ["VND", "USD", "CNY", "DONG", "DD", "D"]
        .iter()
        .any(|suffix| folded == *suffix)
}

fn plausible_number_token(text: &str, start: usize, end: usize) -> bool {
    if text[..start]
        .chars()
        .next_back()
        .is_some_and(|ch| ch.is_alphabetic())
    {
        return false;
    }
    if let Some(after) = text[end..].chars().next() {
        if after.is_alphabetic() {
            let run: String = text[end..]
                .chars()
                .take_while(|ch| ch.is_alphabetic())
                .take(8)
                .collect();
            let folded = fold(&run);
            if !is_currency_suffix(&folded) && !is_quantity_unit(&folded) && folded != "X" {
                return false;
            }
        }
    }
    true
}

fn parse_quantity(raw: &str) -> Option<f64> {
    let cleaned: String = raw
        .chars()
        .filter(|ch| ch.is_ascii_digit() || *ch == '.' || *ch == ',')
        .collect();
    if cleaned.is_empty() || cleaned.matches('.').count() + cleaned.matches(',').count() > 1 {
        return None;
    }
    let value: f64 = cleaned.replace(',', ".").parse().ok()?;
    (value > 0.0 && value <= 10_000.0).then_some(value)
}

/// True when `index` sits inside an unclosed `(` ... `)`, e.g. the `88` of an
/// OCR-mangled `(VAT: 88)`. Such a number is never a quantity.
fn inside_parentheses(text: &str, index: usize) -> bool {
    let before = &text[..index];
    before.matches('(').count() > before.matches(')').count()
}

fn is_small_integer(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 3
        && raw.chars().all(|ch| ch.is_ascii_digit())
        && raw
            .parse::<u32>()
            .is_ok_and(|value| (1..=999).contains(&value))
}

/// Matches the per-line VAT label printed by Bách Hóa Xanh and similar POS:
/// `(VAT:8%)`, `(VAT: 8 %)`, and the OCR-mangled `(VA? 88)`.
fn vat_marker_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\(\s*(?:V\s*A\s*[T?]?|G\s*T\s*G\s*T)\s*[:.;]?\s*(\d{1,2}(?:[.,]\d+)?)\s*%?\s*\)",
        )
        .expect("static vat marker regex")
    })
}

/// Bare `VAT 8%` rate without parentheses.
fn bare_vat_rate_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(?:VAT|GTGT)\s*[:.]?\s*(\d{1,2}(?:[.,]\d+)?)\s*%")
            .expect("static vat rate regex")
    })
}

/// Remove the printed VAT marker from a row and return its rate (`8%`). The
/// removed span is blanked so its digits cannot be mistaken for a quantity or
/// a price (the `88` bug on Bách Hóa Xanh rows).
fn strip_vat_rate(line: &str) -> (String, Option<String>) {
    let mut rate = None;
    let mut out = line.to_string();
    for regex in [vat_marker_re(), bare_vat_rate_re()] {
        let Some(caps) = regex.captures(&out) else {
            continue;
        };
        let Some(mut value) = caps
            .get(1)
            .and_then(|m| m.as_str().replace(',', ".").parse::<f64>().ok())
        else {
            continue;
        };
        // Windows OCR often reads `8%)` as `88)`: a doubled digit is the rate,
        // not an 88% VAT rate.
        if value > 50.0 {
            let rounded = value.round() as i64;
            if (11..=99).contains(&rounded) && rounded % 11 == 0 {
                value = (rounded / 11) as f64;
            }
        }
        if !(1.0..=50.0).contains(&value) {
            continue;
        }
        rate = Some(if value.fract().abs() < f64::EPSILON {
            format!("{}%", value as i64)
        } else {
            format!("{value}%")
        });
        let whole = caps.get(0).expect("whole VAT match");
        out.replace_range(
            whole.start()..whole.end(),
            &" ".repeat(whole.as_str().len()),
        );
    }
    (out, rate)
}

fn rate_percent(rate: &str) -> Option<f64> {
    rate.trim_end_matches('%')
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|value| *value > 0.0)
}

/// VAT included in `amount` at `rate` percent (receipt prices are VAT-inclusive).
fn included_vat(amount: i64, rate: &str) -> Option<i64> {
    let rate = rate_percent(rate)?;
    Some(((amount as f64) * rate / (100.0 + rate)).round() as i64)
}

#[derive(Debug)]
struct ItemToken {
    raw: String,
    start: usize,
    end: usize,
    value: i64,
    is_money: bool,
}

/// Windows OCR sometimes reads the three zeros of a thousands group as
/// letters (`125 ooo`, `125.oco`, `13 OOO`). Turn those groups back into
/// `.000`. The digit in front is kept so `125 ooo` becomes `125.000`.
fn normalize_ocr_zeros(text: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    static S_ZEROS: OnceLock<Regex> = OnceLock::new();
    static S_THOUSANDS: OnceLock<Regex> = OnceLock::new();
    static GLUED_DIGIT: OnceLock<Regex> = OnceLock::new();
    let re = RE
        .get_or_init(|| Regex::new(r"(\d)\s*[.,]?\s*[oOcC]{3}\b").expect("static ocr zeros regex"));
    let zeros = re.replace_all(text, "$1.000");
    // `125.000` can arrive as `12sooo`, `3S.ooo` or `12S000`.
    let zeros = S_ZEROS
        .get_or_init(|| Regex::new(r"(\d)([sS])[.,]?[oO0]{3}\b").expect("static s zeros regex"))
        .replace_all(&zeros, "${1}5.000");
    let zeros = S_THOUSANDS
        .get_or_init(|| Regex::new(r"(\d)[sS](\d{3})\b").expect("static s thousands regex"))
        .replace_all(&zeros, "${1}5.$2");
    // `60,0001` = a three-digit group with a glued stray digit (a quantity
    // column bleeding into the price); the price is still `60,000`.
    GLUED_DIGIT
        .get_or_init(|| Regex::new(r"(\d{2,3}[.,]\d{3})[1-9]\b").expect("static glued digit regex"))
        .replace_all(&zeros, "$1")
        .into_owned()
}

/// Quantity as printed, but `01`/`1.00`/`1,00` become `1`.
fn normalize_quantity(raw: &str) -> String {
    let trimmed = raw.trim();
    if !trimmed.is_empty() && trimmed.chars().all(|ch| ch.is_ascii_digit()) {
        if let Ok(value) = trimmed.parse::<u64>() {
            return value.to_string();
        }
    }
    let cleaned = trimmed.replace(',', ".");
    if let Some((whole, fraction)) = cleaned.split_once('.') {
        if !whole.is_empty()
            && !fraction.is_empty()
            && fraction.chars().all(|ch| ch == '0')
            && whole.chars().all(|ch| ch.is_ascii_digit())
        {
            if let Ok(value) = whole.parse::<u64>() {
                return value.to_string();
            }
        }
    }
    trimmed.to_string()
}

/// Normalize a product cell: column bars/underscores read as spaces and
/// stray leading/trailing punctuation removed (`.cafe_ PHƯƠNG` → `cafe PHƯƠNG`).
fn clean_item_name(text: &str) -> String {
    let replaced = text.replace(['|', '¦', '_', '{', '}', '[', ']', '~', ':'], " ");
    collapse_spaces(replaced.trim().trim_matches(|ch: char| {
        matches!(
            ch,
            ':' | '|' | '-' | '*' | '.' | ',' | ';' | '_' | '{' | '}' | '[' | ']' | '~'
        ) || ch.is_whitespace()
    }))
}

fn parse_item_line(line: &str, currency: &str, in_items: bool) -> Option<ReceiptItem> {
    let original = line.trim();
    if original.is_empty() {
        return None;
    }
    let (without_vat, vat_rate) = strip_vat_rate(original);
    let normalized = normalize_amount_spacing(&normalize_ocr_zeros(&without_vat));
    let token_re = Regex::new(r"-?\d[\d.,]*\d|-?\d").ok()?;
    let range = total_range(currency);
    let mut tokens = Vec::new();
    for found in token_re.find_iter(&normalized) {
        if !plausible_number_token(&normalized, found.start(), found.end()) {
            continue;
        }
        let raw = found.as_str().to_string();
        if raw.chars().filter(char::is_ascii_digit).count() > 13 {
            continue;
        }
        let Some(value) = parse_number_for(&raw, currency) else {
            continue;
        };
        let followed_by_unit = quantity_unit_after(&normalized[found.end()..]);
        let preceded_by_unit = quantity_unit_before(&normalized[..found.start()]);
        let plausible_money = is_plausible_money_token(&raw, currency);
        let is_money = plausible_money
            && value > 0
            && range.contains(&value)
            && !followed_by_unit
            && !preceded_by_unit;
        tokens.push(ItemToken {
            raw,
            start: found.start(),
            end: found.end(),
            value,
            is_money,
        });
    }

    // Price columns are the trailing money tokens of the row (unit price,
    // line total, and on Bách Hóa Xanh also the struck-through list price).
    // Earlier money-sized numbers belong to the product name, e.g.
    // "HTInvoice 1000 số | Gói | 1 | 1.200.000 | 1.200.000".
    let mut money_indexes: Vec<usize> = Vec::new();
    for (index, token) in tokens.iter().enumerate().rev() {
        if !token.is_money || money_indexes.len() == 3 {
            break;
        }
        money_indexes.push(index);
    }
    money_indexes.reverse();
    let money_count = money_indexes.len();
    if money_count == 0 || (money_count == 1 && !in_items) {
        return None;
    }

    let first_money_index = money_indexes[0];
    let first_money_start = tokens[first_money_index].start;

    // Bách Hóa Xanh prints the struck-through list price, the paid unit price
    // and the line total: `1 50.000 40.000 (VAT:8%) 40.000`.
    let (unit_price_minor, amount_minor, list_price_minor) = match money_count {
        1 => (None, Some(tokens[money_indexes[0]].value), None),
        2 => (
            Some(tokens[money_indexes[0]].value),
            Some(tokens[money_indexes[1]].value),
            None,
        ),
        _ => {
            let amount = tokens[money_indexes[money_count - 1]].value;
            let unit = tokens[money_indexes[money_count - 2]].value;
            let list = tokens[money_indexes[money_count - 3]].value;
            (Some(unit), Some(amount), (list > unit).then_some(list))
        }
    };

    // Prefer a quantity at the start of the row (`1 40.000 ...`). On
    // e-invoice tables the row often starts with the printed STT and has the
    // quantity later: `1 Phi dich vu khic Göi 1.00 125000 125000`, where the
    // leading `1` must be dropped from the product name instead of becoming
    // its quantity. Only fall back to the last small number before the first
    // price when the row does not start with one, and never take a number
    // inside parentheses. A two-digit "quantity" with no unit price is an OCR
    // artefact (`88` read from `(VAT:8%)`), so drop it instead.
    let quantity_is_consistent = |token: &ItemToken| {
        let quantity = parse_quantity(&token.raw).unwrap_or(0.0);
        match (unit_price_minor, amount_minor) {
            (Some(unit), Some(amount)) if unit > 0 => {
                ((unit as f64 * quantity).round() as i64 - amount).abs() <= 1
            }
            _ => quantity <= 9.0,
        }
    };
    let leading_number = tokens
        .first()
        .filter(|token| !token.is_money && token.start <= 2 && is_small_integer(token.raw.trim()));
    let mut stt_token: Option<&ItemToken> = None;
    let mut quantity_token: Option<&ItemToken> = None;
    if let Some(first) = leading_number {
        if let Some(later) = tokens[..first_money_index].iter().find(|token| {
            !token.is_money
                && token.start >= first.end
                && parse_quantity(&token.raw).is_some()
                && quantity_is_consistent(token)
        }) {
            stt_token = Some(first);
            quantity_token = Some(later);
        } else if quantity_is_consistent(first) {
            quantity_token = Some(first);
        }
    }
    if quantity_token.is_none() {
        quantity_token = tokens[..first_money_index]
            .iter()
            .rev()
            .find(|token| {
                !token.is_money
                    && !inside_parentheses(&normalized, token.start)
                    && parse_quantity(&token.raw).is_some_and(|quantity| quantity <= 1_000.0)
            })
            .filter(|token| quantity_is_consistent(token));
    }
    let name_start = stt_token.map(|token| token.end).unwrap_or(0);
    let name_end = quantity_token
        .map(|token| token.start)
        .unwrap_or(first_money_start);
    let name = clean_item_name(&normalized[name_start..name_end]);

    let quantity_value = quantity_token
        .and_then(|token| parse_quantity(&token.raw))
        .unwrap_or(1.0);
    let discount_minor = list_price_minor.and_then(|list| {
        let per_unit = list - unit_price_minor?;
        (per_unit > 0).then(|| (per_unit as f64 * quantity_value).round() as i64)
    });
    let vat_minor = match (vat_rate.as_deref(), amount_minor) {
        (Some(rate), Some(amount)) => included_vat(amount, rate),
        _ => None,
    };

    Some(ReceiptItem {
        name,
        quantity: quantity_token.map(|token| normalize_quantity(&token.raw)),
        unit_price_minor,
        amount_minor,
        vat_minor,
        vat_rate,
        discount_minor,
        raw: original.to_string(),
    })
}

/// A line above a price row that is a product name (`kem đánh răng p/s ...`,
/// `tính 230g`) rather than a header, total, address or quantity row.
fn looks_like_item_name(folded: &str, line: &str, currency: &str) -> bool {
    if folded.chars().filter(|ch| ch.is_alphabetic()).count() < 2 {
        return false;
    }
    // Column-header continuation lines (`SL`, `DVT`, `Giá`, `T.Tiền`) are not
    // product names even when they sit on their own row below `Mặt hàng ...`.
    const COLUMN_HEADERS: [&str; 12] = [
        "SL",
        "DVT",
        "DV TINH",
        "DON VI TINH",
        "DON GIA",
        "GIA",
        "T.TIEN",
        "T TIEN",
        "THANH TIEN",
        "SO LUONG",
        "STT",
        "DON VI",
    ];
    if COLUMN_HEADERS.contains(&folded.trim().trim_matches([':', '.', '-'])) {
        return false;
    }
    let range = total_range(currency);
    if numbers_in_amount_line(line, currency)
        .into_iter()
        .any(|value| range.contains(&value.abs()))
    {
        return false;
    }
    if line.contains(':')
        && folded.split(':').next().is_some_and(|head| {
            ["SL", "GIA", "TONG", "NGAY", "SO", "MA", "DC", "DT"]
                .iter()
                .any(|label| head.trim() == *label)
        })
    {
        return false;
    }
    true
}

/// Read expense lines from the items table of a receipt. Summary/footer rows
/// (totals, VAT, cash paid/change, bank/address lines) are deliberately skipped.
fn find_items(lines: &[&str], currency: &str) -> Vec<ReceiptItem> {
    let mut in_items = false;
    let mut items = Vec::new();
    let mut pending_name: Vec<String> = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        let line = lines[index];
        let folded = collapse_spaces(&fold(line));
        if folded.is_empty() {
            index += 1;
            continue;
        }
        if is_item_header(&folded) {
            in_items = true;
            pending_name.clear();
            index += 1;
            continue;
        }
        if is_item_end(&folded, line, currency) {
            in_items = false;
            pending_name.clear();
            index += 1;
            continue;
        }
        if is_item_noise(&folded, line) {
            pending_name.clear();
            index += 1;
            continue;
        }
        if let Some(mut item) = parse_item_line(line, currency, in_items) {
            let mut consumed = 0usize;

            // Product names often sit on the line(s) above the price row; in
            // two-line table cells the second half (`HOÀNG LỬA`) shares the
            // row with prices while `Cafe PHƯƠNG` is above it.
            if !pending_name.is_empty() {
                let pending = clean_item_name(&pending_name.join(" "));
                let current = clean_item_name(&item.name);
                item.name = clean_item_name(&format!("{pending} {current}"));
            }
            pending_name.clear();

            // Quantity printed on its own OCR line below the row (`2` under
            // `Kem thập cẩm | 2 | Kem | 115,000 | 230,000`). Only accept it when
            // unit price × quantity still matches the line total.
            if item.quantity.is_none() {
                if let Some(next) = lines.get(index + 1) {
                    let next_trimmed = next.trim();
                    if is_small_integer(next_trimmed) {
                        if let Some(quantity) = parse_quantity(next_trimmed) {
                            let consistent = match (item.unit_price_minor, item.amount_minor) {
                                (Some(unit), Some(amount)) if unit > 0 => {
                                    ((unit as f64 * quantity).round() as i64 - amount).abs() <= 1
                                }
                                _ => quantity <= 9.0,
                            };
                            if consistent {
                                item.quantity = Some(normalize_quantity(next_trimmed));
                                consumed += 1;
                            }
                        }
                    }
                }
            }

            // The row's last column (`3S.ooo` = 35.000) was split onto the
            // next OCR line: a single-money-token row then holds the unit
            // price and the next pure amount is the line total.
            if item.unit_price_minor.is_none() && item.amount_minor.is_some() {
                if let Some(next) = lines.get(index + 1 + consumed) {
                    let next_folded = collapse_spaces(&fold(next));
                    if !looks_like_contact_line(&next_folded, next) && looks_like_amount_line(next)
                    {
                        let range = total_range(currency);
                        let next_amount = numbers_in_amount_line(next, currency)
                            .into_iter()
                            .find(|value| range.contains(value));
                        if let Some(next_amount) = next_amount {
                            let quantity = item
                                .quantity
                                .as_deref()
                                .and_then(parse_quantity)
                                .unwrap_or(1.0);
                            let unit = item.amount_minor.unwrap_or(0);
                            let consistent =
                                ((unit as f64 * quantity).round() as i64 - next_amount).abs() <= 1;
                            if consistent {
                                item.unit_price_minor = Some(unit);
                                item.amount_minor = Some(next_amount);
                                consumed += 1;
                            }
                        }
                    }
                }
            }

            item.name = clean_item_name(&item.name);
            pending_name.clear();
            // A lone amount with no name is a footer/rounding row, not an item.
            if item.name.chars().filter(|ch| ch.is_alphabetic()).count() < 2
                && item.unit_price_minor.is_none()
            {
                index += 1 + consumed;
                continue;
            }
            items.push(item);
            index += 1 + consumed;
            continue;
        }
        if in_items && looks_like_item_name(&folded, line, currency) {
            let name = clean_item_name(line);
            if !name.is_empty() {
                // A parenthesised variant on the following line belongs to the
                // product just above (`(Trà Kiwi)` after the Green Tea row).
                if name.starts_with('(') && pending_name.is_empty() {
                    if let Some(last) = items.last_mut() {
                        if !last.name.is_empty() && !last.name.contains(&name) {
                            last.name = clean_item_name(&format!("{} {}", last.name, name));
                        }
                        index += 1;
                        continue;
                    }
                }
                if pending_name.len() < 3 {
                    pending_name.push(name);
                }
            }
        }
        index += 1;
    }
    items
}

/// When Windows OCR loses the VAT digits on a few rows (`(VAT:u)`), reuse the
/// most common printed rate of the same receipt for rows that clearly carry a
/// VAT marker.
fn fill_missing_vat_rates(items: &mut [ReceiptItem]) {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for item in items.iter() {
        let Some(rate) = &item.vat_rate else {
            continue;
        };
        match counts.iter_mut().find(|(known, _)| known == rate) {
            Some((_, count)) => *count += 1,
            None => counts.push((rate.clone(), 1)),
        }
    }
    let Some((dominant, _)) = counts.iter().max_by_key(|(_, count)| *count).cloned() else {
        return;
    };
    for item in items.iter_mut() {
        if item.vat_rate.is_some() || item.vat_minor.is_some() {
            continue;
        }
        let folded = fold(&item.raw);
        if !(folded.contains("(VAT") || folded.contains("(VA") || folded.contains("(GTGT")) {
            continue;
        }
        let Some(amount) = item.amount_minor else {
            continue;
        };
        item.vat_minor = included_vat(amount, &dominant);
        item.vat_rate = Some(dominant.clone());
    }
}

/// Receipt-level saving printed at the till (`Tiết kiệm`, `Giảm giá`, ...).
fn find_receipt_discount(lines: &[&str], currency: &str) -> Option<i64> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let regex = RE.get_or_init(|| {
        // `Giảm 10%: 10.000` and `Giảm 20% = 10.000` carry a rate before the
        // saved amount; consume the rate first so it is not read as 10 đồng.
        Regex::new(
            r"(?:TIET\s*KIEM|GIAM(?:\s*GIA)?|CHIET\s*KHAU|KHUYEN\s*MAI|DISCOUNT|SAVING)(?:\s*[:.]?\s*\d{1,2}(?:[.,]\d+)?\s*%)?[^\d]{0,10}(\d[\d.,]*\d|\d)",
        )
        .expect("static discount regex")
    });
    let range = total_range(currency);
    for line in lines {
        let folded = collapse_spaces(&fold(line));
        if looks_like_contact_line(&folded, line) {
            continue;
        }
        let Some(caps) = regex.captures(&folded) else {
            continue;
        };
        let Some(raw_match) = caps.get(1) else {
            continue;
        };
        let raw = raw_match.as_str().trim_end_matches(['.', ',']);
        if folded[raw_match.end()..].starts_with('%') {
            continue;
        }
        if !is_plausible_money_token(raw, currency) {
            continue;
        }
        let Some(value) = parse_number_for(raw, currency) else {
            continue;
        };
        // A bare 1-2 digit value next to the label is a rate, not money.
        if (value > 20 || raw.contains(['.', ','])) && range.contains(&value) {
            return Some(value);
        }
    }
    None
}

fn items_amount_sum(items: &[ReceiptItem]) -> Option<i64> {
    if items.is_empty() || !items.iter().all(|item| item.amount_minor.is_some()) {
        return None;
    }
    Some(items.iter().filter_map(|item| item.amount_minor).sum())
}

/// Largest valid printed amount on a paid/change label line, or on the line
/// right below it when OCR splits the amount off the label.
fn amount_on_label_line(line: &str, currency: &str) -> Option<i64> {
    let range = total_range(currency);
    numbers_in_amount_line(strip_section_prefix(line), currency)
        .into_iter()
        .filter(|value| range.contains(value))
        .max()
}

fn is_paid_label(folded: &str) -> bool {
    [
        "KHACH DUA",
        "KHACH TRA",
        "TIEN KHACH",
        "KHACH THANH TOAN",
        "TIEN THANH TOAN",
        "TIEN CAN THANH TOAN",
        "TIEN MAT",
    ]
    .iter()
    .any(|label| folded.contains(label))
}

fn is_change_label(folded: &str) -> bool {
    folded.contains("THOI LAI")
        || folded.contains("TH6I LAI")
        || folded.contains("TIEN THOI")
        || folded.contains("TIEN THUA")
        || folded.contains("TRA LAI")
        || folded.contains("TRA KHACH")
}

fn labeled_amounts(lines: &[&str], currency: &str, is_label: impl Fn(&str) -> bool) -> Vec<i64> {
    let range = total_range(currency);
    let mut values: Vec<i64> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let folded = collapse_spaces(&fold(line));
        if looks_like_contact_line(&folded, line) || !is_label(&folded) {
            continue;
        }
        let mut value = amount_on_label_line(line, currency);
        if value.is_none() {
            if let Some(next) = lines.get(index + 1) {
                let next = strip_section_prefix(next);
                let next_folded = collapse_spaces(&fold(next));
                if !looks_like_contact_line(&next_folded, next) && looks_like_amount_line(next) {
                    value = numbers_in_amount_line(next, currency)
                        .into_iter()
                        .find(|value| range.contains(value));
                }
            }
        }
        if let Some(value) = value {
            if !values.contains(&value) {
                values.push(value);
            }
        }
    }
    values
}

/// Recover a total the OCR missed by arithmetic instead of guessing: only when
/// the printed line totals are complete and a printed payment/change row
/// corroborates them (`Khách đưa == tổng hàng`, or `Khách đưa - Thối lại`).
/// A printed discount may explain `tổng hàng - giảm giá`.
fn infer_total_from_evidence(
    lines: &[&str],
    currency: &str,
    items: &[ReceiptItem],
    discount_minor: Option<i64>,
) -> Option<i64> {
    let items_sum = items_amount_sum(items)?;
    if items_sum <= 0 {
        return None;
    }
    let mut nets = vec![items_sum];
    if let Some(discount) = discount_minor {
        if discount > 0 && discount < items_sum {
            nets.push(items_sum - discount);
        }
    }
    let paid = labeled_amounts(lines, currency, |folded| {
        total_priority(folded).is_none() && is_paid_label(folded)
    });
    for net in &nets {
        if paid.contains(net) {
            return Some(*net);
        }
    }
    let change = labeled_amounts(lines, currency, is_change_label);
    for &given in &paid {
        for &back in &change {
            if given > back && nets.contains(&(given - back)) {
                return Some(given - back);
            }
        }
    }
    None
}

/// Cash rounding at the till: `Tiền mặt làm tròn ... 208.000` for a 207.900
/// total gives `100`.
fn find_rounding(lines: &[&str], total: Option<i64>, currency: &str) -> Option<i64> {
    let total = total?;
    for (index, line) in lines.iter().enumerate() {
        let folded = fold(line);
        if !(folded.contains("LAM TRON") || folded.contains("ROUNDING")) {
            continue;
        }
        let mut paid = numbers_in_amount_line(line, currency)
            .last()
            .copied()
            .filter(|paid| (*paid - total).abs() <= 5_000);
        if paid.is_none() {
            // The rounded cash amount is often printed on the next line, after
            // the `Tiết kiệm` amount on the label line.
            paid = lines
                .get(index + 1)
                .filter(|next| looks_like_amount_line(next))
                .and_then(|next| numbers_in_amount_line(next, currency).last().copied())
                .filter(|paid| (*paid - total).abs() <= 5_000);
        }
        if let Some(paid) = paid {
            let diff = paid - total;
            if diff != 0 {
                return Some(diff);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn money(text: &str) -> Option<i64> {
        parse_number(text)
    }

    #[test]
    fn parses_vietnamese_amounts() {
        assert_eq!(money("1.286.000"), Some(1_286_000));
        assert_eq!(money("1,286,000"), Some(1_286_000));
        assert_eq!(money("187,954"), Some(187_954));
        assert_eq!(money("-20.000"), Some(-20_000));
        assert_eq!(money("40000"), Some(40_000));
    }

    #[test]
    fn parses_receipt_with_total_and_date() {
        let text = "CỬA HÀNG MINI MART\nĐC: 12 Nguyễn Trãi, Q.1\nHÓA ĐƠN BÁN HÀNG\nNgày: 14/08/2019\nSố phiếu: 19010904\nMặt hàng SL Giá T.Tiền\nÁo 2 100.000 200.000\nTổng: 200.000\nKhách đưa: 500.000\n";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.seller.as_deref(), Some("CỬA HÀNG MINI MART"));
        assert_eq!(fields.date.as_deref(), Some("2019-08-14"));
        assert_eq!(fields.invoice_number.as_deref(), Some("19010904"));
        assert_eq!(fields.total_minor, Some(200_000));
        assert_eq!(fields.currency, "VND");
    }

    #[test]
    fn ignores_total_quantity_and_prefers_total_label() {
        let text = "BÁCH HÓA XANH\nNgày CT: 16/07/2021 07:36\nTổng SL: 15\nTổng tiền: 187,954\nTiền cả thẻ: 187,500\nThanh toán: 0\n";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.total_minor, Some(187_954));
        assert_eq!(fields.date.as_deref(), Some("2021-07-16"));
    }

    #[test]
    fn reads_vat_when_printed_as_amount() {
        let text = "GÒ COFFEE\nNgày: 01/02/2022\nTổng cộng: 334.000\nVAT (100%) 167.000\n";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.total_minor, Some(334_000));
        assert_eq!(fields.vat_minor, Some(167_000));
    }

    #[test]
    fn does_not_treat_vat_percent_as_amount() {
        let text = "MOTA CAFE\nNgày: 17/11/18\nTiền hàng: 95.000\nGiảm 10%: 10.000\nVAT 10%\nTổng: 85.000\n";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.total_minor, Some(85_000));
        assert_eq!(fields.vat_minor, None);
    }

    #[test]
    fn two_digit_year_and_unknown_seller() {
        let text = "Ngày 11/04/22\nSố: 042200273\nTổng: 1.286.000\n";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.date.as_deref(), Some("2022-04-11"));
        assert_eq!(fields.total_minor, Some(1_286_000));
        assert_eq!(fields.seller, None);
    }

    #[test]
    fn tolerates_ocr_mangled_total_labels() {
        // Windows OCR without the Vietnamese language pack turns "Tổng" into
        // "T6nq"/"T6ng tibn" and "tiền" into "tibn".
        let text = "GÒ COFFEE\nT6nq thånh tién 167.000\nT6nq cong 334.000\n";
        assert_eq!(parse_receipt_text(text).total_minor, Some(334_000));

        let text =
            "PHIÉU THANH TOÁN\n21070052990051966\nT6ng tibn: 187,954\nTlén cb thé: 187,500\n";
        assert_eq!(parse_receipt_text(text).total_minor, Some(187_954));
    }

    #[test]
    fn tolerates_tesseract_vietnamese_misreads() {
        // Tesseract with vie.traineddata keeps most diacritics but still
        // misreads "Tổng" as "Téng"/"Teng" and splits "Tiền khách trả".
        let text = "GÒ COFFEE\nNgày: 01/02/2022\nTien khách, trả 334,000,\n";
        assert_eq!(parse_receipt_text(text).total_minor, Some(334_000));

        let text = "NANA SHOP\nNgày: 05/09/2018\nTéng: 700,000.\n";
        assert_eq!(parse_receipt_text(text).total_minor, Some(700_000));

        // "$0"/"$6" here are Tesseract reading "Số", not US dollars.
        let text = "HÓA ĐƠN BÁN HÀNG\n$0: H0010222-0134\nTổng: 334.000\n";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.currency, "VND");
        assert_eq!(fields.total_minor, Some(334_000));
    }

    #[test]
    fn ignores_quantities_as_totals() {
        // 0.914 kg is a weight, not money; no printed total must stay empty.
        let text = "OVI\ncam sånh (kg)\n0.914\nPhil thanh toån:\n";
        assert_eq!(parse_receipt_text(text).total_minor, None);
    }

    #[test]
    fn parses_foreign_currency_receipts() {
        let text = "ACME STORE\nDate: 01/02/2026\nInvoice: INV-2026\nSubtotal 8.50\nVAT 1.70\nTOTAL USD 10.00\n";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.currency, "USD");
        assert_eq!(fields.total_minor, Some(1_000));
        assert_eq!(fields.vat_minor, Some(170));

        let text = "BILL\nTổng cộng: $10\n";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.currency, "USD");
        assert_eq!(fields.total_minor, Some(1_000));

        let text = "上海餐厅\n日期 03/04/2026\nTOTAL ¥88.50\n";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.currency, "CNY");
        assert_eq!(fields.total_minor, Some(8_850));

        let text = "SHOP\nGrand Total: 1,234.56 USD\n";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.currency, "USD");
        assert_eq!(fields.total_minor, Some(123_456));

        // VND parsing stays unchanged.
        let text = "QUAN CAFE\nTổng: 45.000\n";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.currency, "VND");
        assert_eq!(fields.total_minor, Some(45_000));
    }

    #[test]
    fn joins_spaced_and_bullet_thousands_separators() {
        assert_eq!(
            normalize_amount_spacing("Tbng tién: 207 . 900"),
            "Tbng tién: 207.900"
        );
        assert_eq!(normalize_amount_spacing("207 • 900"), "207.900");
        assert_eq!(normalize_amount_spacing("207 900"), "207.900");
        // Item rows with quantity + price must not be glued together.
        assert_eq!(
            normalize_amount_spacing("1 40.000 40.000"),
            "1 40.000 40.000"
        );
        assert_eq!(normalize_amount_spacing("36.000 36.000"), "36.000 36.000");
        assert!(looks_like_amount_line("(207.900đ)"));
        assert!(looks_like_amount_line("207.900"));
        assert!(!looks_like_amount_line("OV2C1864612656949"));
    }

    #[test]
    fn header_lines_are_not_totals_but_totals_mentioning_invoice_or_form_are() {
        assert_eq!(total_priority(&fold("PHIẾU THANH TOÁN")), None);
        assert_eq!(total_priority(&fold("HÓA ĐƠN THANH TOÁN")), None);
        assert!(total_priority(&fold("Tổng tiền phiếu: 100.000")).is_some());
        assert!(total_priority(&fold("Tổng cộng hóa đơn: 100.000")).is_some());
    }

    #[test]
    fn reads_bach_hoa_xanh_receipt_with_english_windows_ocr() {
        // Raw Windows OCR (en-US, no Vietnamese pack) plus the zoomed total-row
        // pass. The table header is not the seller and the rounded cash line
        // (208.000) is not the total.
        let text = "\
PHXÉU THANH TOAN BACH XANH
CT, OV2C1864612656949
19/12/2026 t2taa - svc2SBt90
Giå bån (VAT) Thånh tién
1 40.000 (VAT: 40.000
1 14.000 (VAT:u) 14.000
1 36.000 36.000
Tbag tibn: 207 .900
kL$mt 3d .500d) 208.000
";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.seller.as_deref(), Some("BACH XANH"));
        assert_eq!(fields.date.as_deref(), Some("2026-12-19"));
        assert_eq!(fields.invoice_number.as_deref(), Some("OV2C1864612656949"));
        assert_eq!(fields.total_minor, Some(207_900));
        // Item-table VAT columns are prices, not the receipt VAT.
        assert_eq!(fields.vat_minor, None);
        assert_eq!(fields.currency, "VND");
        assert!(fields.warnings.is_empty(), "{:?}", fields.warnings);
        assert_eq!(fields.items.len(), 3, "{:?}", fields.items);
        assert_eq!(fields.items[0].quantity.as_deref(), Some("1"));
        assert_eq!(fields.items[0].unit_price_minor, Some(40_000));
        assert_eq!(fields.items[0].amount_minor, Some(40_000));
        assert_eq!(fields.items[1].amount_minor, Some(14_000));
        assert_eq!(fields.items[2].amount_minor, Some(36_000));
        assert!(fields.items[0].raw.contains("(VAT:"));
    }

    #[test]
    fn parses_receipt_items_without_capturing_totals_or_cash() {
        let text = "CỬA HÀNG MINI MART\nĐC: 12 Nguyễn Trãi, Q.1\nHÓA ĐƠN BÁN HÀNG\nNgày: 14/08/2019\nSố phiếu: 19010904\nMặt hàng SL Giá T.Tiền\nÁo 2 100.000 200.000\nTổng: 200.000\nKhách đưa: 500.000\n";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.items.len(), 1, "{:?}", fields.items);
        let item = &fields.items[0];
        assert_eq!(item.name, "Áo");
        assert_eq!(item.quantity.as_deref(), Some("2"));
        assert_eq!(item.unit_price_minor, Some(100_000));
        assert_eq!(item.amount_minor, Some(200_000));

        // GÒ COFFEE real Windows OCR output (en-US): rows with unit price and
        // line total; total/VAT/cash lines must not become items.
        let ocr = "\
GO corecc
DC: 543/' Phan van Tri, GO vap. HCM
SOT: 0388172131
HOÅ DON THANH TOÅN
so : HD010222-0134
Ngåy: 01/02/2022
01/02/2022 1885 ra• 01 '02/2022 1932
hång. Khåch lé
u ngån: thu ngån
n hång D.giå SL
üa tuci duong den 28.000 28,000
Yaourt dåu 32.000 32.000
Lipton go 40.000 40.000
Trå loi våi 32.000 32.000
Milo Dim 35.000 35.000
T6ng thånh tién 167.000
VAT (100%) 167,000
T6ng cong 167.000
Tlén khich trå
Tien thira 334,000
";
        let fields = parse_receipt_text(ocr);
        assert_eq!(fields.total_minor, Some(167_000));
        let names: Vec<&str> = fields.items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "üa tuci duong den",
                "Yaourt dåu",
                "Lipton go",
                "Trå loi våi",
                "Milo Dim"
            ]
        );
        let sum: i64 = fields
            .items
            .iter()
            .filter_map(|item| item.amount_minor)
            .sum();
        assert_eq!(sum, 167_000);
        assert!(
            fields
                .items
                .iter()
                .all(|item| !item.raw.to_lowercase().contains("t6ng")
                    && !item.raw.to_lowercase().contains("vat"))
        );

        // Quantity printed on its own OCR line; rows still keep names/prices.
        let text = "\
HOA DON BAN HANG
Mat hang SL DVT Gia T.Tien
Kem thap cam Kem 115,000 230,000
2
DS xay tra xanh ly 60,000 60,000
1
HOANG LUA 4 249,000 996,000
Tong: 1.286.000
Khach dua 1.128.000
";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.total_minor, Some(1_286_000));
        assert_eq!(fields.items.len(), 3, "{:?}", fields.items);
        assert_eq!(fields.items[0].unit_price_minor, Some(115_000));
        assert_eq!(fields.items[0].amount_minor, Some(230_000));
        assert_eq!(fields.items[2].name, "HOANG LUA");
        assert_eq!(fields.items[2].quantity.as_deref(), Some("4"));
        assert_eq!(fields.items[2].amount_minor, Some(996_000));
    }

    #[test]
    fn reads_bach_hoa_xanh_names_vat_rates_and_savings() {
        let text = "\
PHIẾU THANH TOÁN BÁCH HÓA XANH
số CT: OV201864612656949
19/12/2026 12:22 - NV:238198
SL Giá bán(VAT) Thành tiền
kem đánh răng p/s trắng răng than hoạt
tính 230g
1 50.000 40.000 (VAT:8%) 40.000
hành lá - ngò rí gói 100gr
1 8.900 (VAT:5%) 8.900
xúc xích superwao xông khói ponnie bịch
450g (cb)
1 75.000 46.500 (VAT:8%) 46.500
mì trộn miliket hương vị carbonara gói
117g
1 14.200 (VAT:8%) 14.200
bánh magic cracker kem phô mai 108gx24
1 13.700 (VAT:8%) 13.700
mì 3 miền gold bò rau thơm 75g*30
2 5.300 (VAT:8%) 10.600
mì omachi diamond bắp bò hầm đùa chua
gói 121g/125g
1 14.000 (VAT:8%) 14.000
mì goreng iga penyet xào khô vị sườn
gói 80gr
2 6.000 (VAT:8%) 12.000
mì goreng xào khô vị đặc biệt gói 85gr
2 6.000 (VAT:8%) 12.000
mì trứng safoco sợi lớn gói 500gx20
1 36.000 (VAT:8%) 36.000
Tổng tiền:
207.900
Tiền mặt làm tròn (Tiết kiệm: 38.500đ)
208.000
";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.total_minor, Some(207_900));
        assert_eq!(fields.items.len(), 10, "{:?}", fields.items);
        assert_eq!(fields.discount_minor, Some(38_500));
        assert_eq!(fields.rounding_minor, Some(100));

        let first = &fields.items[0];
        assert_eq!(
            first.name,
            "kem đánh răng p/s trắng răng than hoạt tính 230g"
        );
        assert_eq!(first.quantity.as_deref(), Some("1"));
        assert_eq!(first.unit_price_minor, Some(40_000));
        assert_eq!(first.amount_minor, Some(40_000));
        assert_eq!(first.vat_rate.as_deref(), Some("8%"));
        assert_eq!(first.vat_minor, Some(2_963));
        assert_eq!(first.discount_minor, Some(10_000));

        let second = &fields.items[1];
        assert_eq!(second.name, "hành lá - ngò rí gói 100gr");
        assert_eq!(second.vat_rate.as_deref(), Some("5%"));
        assert_eq!(second.vat_minor, Some(424));

        let third = &fields.items[2];
        assert_eq!(
            third.name,
            "xúc xích superwao xông khói ponnie bịch 450g (cb)"
        );
        assert_eq!(third.quantity.as_deref(), Some("1"));
        assert_eq!(third.amount_minor, Some(46_500));
        assert_eq!(third.discount_minor, Some(28_500));

        assert_eq!(fields.items[5].quantity.as_deref(), Some("2"));
        assert_eq!(fields.items[5].amount_minor, Some(10_600));
        assert_eq!(fields.items[9].name, "mì trứng safoco sợi lớn gói 500gx20");
    }

    #[test]
    fn mangled_vat_marker_is_not_a_quantity() {
        let text = "\
HOA DON BAN HANG
SL Gia ban(VAT) Thanh tien
kem danh rang p/s trang rang
1 14 (VA? 88) 46.500
hanh la ngo ri
1 8.900 (VAT:5%) 8.900
Tong: 55.400
";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.items.len(), 2, "{:?}", fields.items);
        let first = &fields.items[0];
        assert_eq!(first.name, "kem danh rang p/s trang rang");
        assert_eq!(first.quantity.as_deref(), Some("1"), "{:?}", first);
        assert_eq!(first.amount_minor, Some(46_500));
        assert_eq!(first.vat_rate.as_deref(), Some("8%"));
        assert_eq!(fields.items[1].vat_rate.as_deref(), Some("5%"));
    }

    #[test]
    fn reads_long_vietnamese_dates_and_section_numbers() {
        let fields = parse_receipt_text("HÓA ĐƠN\nNgày 06 tháng 12 năm 2021\n");
        assert_eq!(fields.date.as_deref(), Some("2021-12-06"));

        let fields = parse_receipt_text("HOA DON\nNgay 06 thang 12 nam 2021\n");
        assert_eq!(fields.date.as_deref(), Some("2021-12-06"));

        // MISA signature-date OCR: "Ngày 11 tháng 02 năm 2020" arrives as
        // "11,022020" after a mangled "Ngày" label.
        let fields = parse_receipt_text("HOA DON\nKS ngQv. 11,022020\n");
        assert_eq!(fields.date.as_deref(), Some("2020-02-11"));

        // "1.2" is a section number, not 120 ₫ of VAT.
        let text = "HOA DON\n1.2 Thue suat GTGT: 10% | Tien thue GTGT: 120.000\n1.4 Tong tien ve (1.1+1.2+1.3):\n4.700.000 VND\n";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.vat_minor, Some(120_000), "{:?}", fields);
        assert_eq!(fields.total_minor, Some(4_700_000));

        // Total label with an amount on the next line, label numbered "1.4".
        let text = "I .4 Tong tien ve (l. VND\n4,700.000\n";
        assert_eq!(parse_receipt_text(text).total_minor, Some(4_700_000));
    }

    #[test]
    fn reads_vna_einvoice() {
        let text = "\
CÔNG TY TNHH DU LỊCH VÀ DỊCH VỤ GIA NGUYỄN
Tổng công ty Hàng không Việt Nam (Vietnam Airlines)
HÓA ĐƠN ĐIỆN TỬ
Ký hiệu: HK/13T
Số: 1136373
Ngày 06 tháng 12 năm 2021
STT Tên hàng hóa, dịch vụ Đơn vị tính Số lượng Đơn giá Thành tiền
WHTDRM | HAN - SGN - HAN | 01 | 4,163,636 | 4,163,636 VND
1.3 Thuế GTGT (10%): 416,363 VND
1.4 Tổng tiền vé (1.1+1.2+1.3): 4,700,000 VND
Tổng số tiền thanh toán (Equivalent amount paid): 4,700,000 VND
";
        let fields = parse_receipt_text(text);
        assert_eq!(
            fields.seller.as_deref(),
            Some("CÔNG TY TNHH DU LỊCH VÀ DỊCH VỤ GIA NGUYỄN")
        );
        assert_eq!(fields.date.as_deref(), Some("2021-12-06"));
        assert_eq!(fields.invoice_number.as_deref(), Some("1136373"));
        assert_eq!(fields.total_minor, Some(4_700_000));
        assert_eq!(fields.vat_minor, Some(416_363));
        assert_eq!(fields.currency, "VND");
        assert_eq!(fields.items.len(), 1, "{:?}", fields.items);
        let item = &fields.items[0];
        assert_eq!(item.name, "WHTDRM HAN - SGN - HAN");
        assert_eq!(item.quantity.as_deref(), Some("1"));
        assert_eq!(item.unit_price_minor, Some(4_163_636));
        assert_eq!(item.amount_minor, Some(4_163_636));
    }

    #[test]
    fn reads_ht_einvoice_with_hoa_don_in_product_name() {
        // Windows OCR without Vietnamese diacritics; the item name itself
        // contains "hóa đơn điện tử" / "HTInvoice" and must stay an item.
        let text = "\
CONG TY CO PHAN CONG NGHE HOA DON DIEN TU HT
MST: 0315638251
HOA DON GIA TRI GIA TANG
Ky hieu: C21TAA
So: 0000001
Ngay 06 thang 12 nam 2021
Ten hang hoa, dich vu | Don vi tinh | So luong | Don gia | Thanh tien
Cung cap hoa don dien tu HTInvoice 1000 so | Goi | 1 | 1.200.000 | 1.200.000
Cong tien hang: 1.200.000
Thue suat GTGT: 10% | Tien thue GTGT: 120.000
Tong cong tien thanh toan: 1.320.000
";
        let fields = parse_receipt_text(text);
        assert_eq!(
            fields.seller.as_deref(),
            Some("CONG TY CO PHAN CONG NGHE HOA DON DIEN TU HT")
        );
        assert_eq!(fields.invoice_number.as_deref(), Some("0000001"));
        assert_eq!(fields.date.as_deref(), Some("2021-12-06"));
        assert_eq!(fields.total_minor, Some(1_320_000), "{:?}", fields);
        assert_eq!(fields.vat_minor, Some(120_000));
        assert_eq!(fields.items.len(), 1, "{:?}", fields.items);
        let item = &fields.items[0];
        assert_eq!(item.name, "Cung cap hoa don dien tu HTInvoice 1000 so Goi");
        assert_eq!(item.quantity.as_deref(), Some("1"));
        assert_eq!(item.unit_price_minor, Some(1_200_000));
        assert_eq!(item.amount_minor, Some(1_200_000));
    }

    #[test]
    fn reads_misa_einvoice_with_exempt_vat_and_decimal_quantity() {
        let text = "\
CONG TY CO PHAN MISA
MST: 0101243150
HOA DON GIA TRI GIA TANG
Ky hieu: MS/20E
So: 0003693
Ngay 11 thang 02 nam 2020
Ten hang hoa dich vu Don vi tinh So luong Don gia Thanh tien
Phi dich vu khac | Goi | 1,00 | 125.000 | 125.000
Cong tien hang: 125.000
Thue suat GTGT: X % | Tien thue GTGT:
Tong cong tien thanh toan: 125.000
";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.seller.as_deref(), Some("CONG TY CO PHAN MISA"));
        assert_eq!(fields.date.as_deref(), Some("2020-02-11"));
        assert_eq!(fields.invoice_number.as_deref(), Some("0003693"));
        assert_eq!(fields.total_minor, Some(125_000));
        // "X %" means VAT-exempt; no VAT amount.
        assert_eq!(fields.vat_minor, None);
        assert_eq!(fields.items.len(), 1, "{:?}", fields.items);
        let item = &fields.items[0];
        assert_eq!(item.name, "Phi dich vu khac Goi");
        assert_eq!(item.quantity.as_deref(), Some("1"));
        assert_eq!(item.unit_price_minor, Some(125_000));
        assert_eq!(item.amount_minor, Some(125_000));
    }

    #[test]
    fn reads_estamp_ocr_zeros_and_standalone_invoice_number() {
        let text = "\
HOA DON DIEN TU
0003693
Mat hang SL Gia T.Tien
Dich vu 1 125 ooo 125 ooo
Tong: 125.000
";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.invoice_number.as_deref(), Some("0003693"));
        assert_eq!(fields.items.len(), 1, "{:?}", fields.items);
        assert_eq!(fields.items[0].unit_price_minor, Some(125_000));
        assert_eq!(fields.items[0].amount_minor, Some(125_000));
        assert_eq!(fields.total_minor, Some(125_000));
    }

    fn fuse_fixture(raw: &str) -> ReceiptFields {
        let texts: Vec<String> = raw
            .split("\n<<<PASS>>>\n")
            .map(str::trim)
            .filter(|pass| !pass.is_empty())
            .map(str::to_string)
            .collect();
        assert_eq!(texts.len(), 5, "fixture must hold five OCR passes");
        fuse_receipt_texts(&texts)
    }

    #[test]
    fn fuses_multipass_vna_einvoice() {
        let fields = fuse_fixture(include_str!("../tests/fixtures/einvoice_passes/vna.txt"));
        let seller = fields.seller.as_deref().unwrap_or("");
        assert!(seller.contains("TNHH") && seller.contains("Du"), "{seller}");
        assert_eq!(fields.date, None);
        assert_eq!(fields.invoice_number.as_deref(), Some("1136373"));
        assert_eq!(fields.total_minor, Some(4_700_000));
        assert_eq!(fields.vat_minor, Some(416_363));
        assert_eq!(fields.currency, "VND");
        assert_eq!(fields.items.len(), 1, "{:?}", fields.items);
        let item = &fields.items[0];
        assert!(
            item.name.contains("HAN") && item.name.contains("SGN"),
            "{item:?}"
        );
        assert_eq!(item.quantity.as_deref(), Some("1"));
        assert_eq!(item.unit_price_minor, Some(4_163_636));
        assert_eq!(item.amount_minor, Some(4_163_636));
    }

    #[test]
    fn fuses_multipass_ht_einvoice() {
        let fields = fuse_fixture(include_str!("../tests/fixtures/einvoice_passes/ht.txt"));
        let seller = fields.seller.as_deref().unwrap_or("");
        assert!(seller.contains("CONG"), "{seller}");
        assert_eq!(fields.total_minor, Some(1_320_000));
        assert_eq!(fields.vat_minor, Some(120_000));
        assert_eq!(fields.currency, "VND");
        assert_eq!(fields.items.len(), 1, "{:?}", fields.items);
        let item = &fields.items[0];
        assert_eq!(item.quantity.as_deref(), Some("1"));
        assert_eq!(item.unit_price_minor, Some(1_200_000));
        assert_eq!(item.amount_minor, Some(1_200_000));
        assert!(
            fields
                .warnings
                .iter()
                .any(|warning| warning.contains("dòng hàng") || warning.contains("Tổng tiền")),
            "{:?}",
            fields.warnings
        );
    }

    #[test]
    fn fuses_multipass_misa_einvoice() {
        let fields = fuse_fixture(include_str!("../tests/fixtures/einvoice_passes/misa.txt"));
        assert_eq!(fields.seller.as_deref(), Some("CONG TY CO PHAN MISA"));
        assert_eq!(fields.date.as_deref(), Some("2020-02-11"));
        assert_eq!(fields.invoice_number.as_deref(), Some("0003693"));
        // "X %" means VAT-exempt; the printed total is too small to OCR, so
        // it is reconciled from the single item row.
        assert_eq!(fields.vat_minor, None);
        assert_eq!(fields.total_minor, Some(125_000));
        assert_eq!(fields.currency, "VND");
        assert_eq!(fields.items.len(), 1, "{:?}", fields.items);
        let item = &fields.items[0];
        assert!(item.name.contains("Phi dich"), "{item:?}");
        assert_eq!(item.unit_price_minor, Some(125_000));
        assert_eq!(item.amount_minor, Some(125_000));
        assert!(
            fields
                .warnings
                .iter()
                .any(|warning| warning.contains("Tổng tiền")),
            "{:?}",
            fields.warnings
        );
    }

    #[test]
    fn strips_vietnamese_diacritics_when_engine_is_not_vietnamese() {
        assert_eq!(deaccent_vietnamese("Kem đánh răng"), "Kem danh rang");
        assert_eq!(deaccent_vietnamese("hành lá ngò gai"), "hanh la ngo gai");
        assert_eq!(deaccent_vietnamese("ĐƯỜNG"), "DUONG");
        assert_eq!(deaccent_vietnamese("Cåp\u{fffd}"), "Cap");

        // Windows OCR with en-US guesses accents randomly; the raw passes are
        // deaccented before parsing so the form holds plain ASCII Vietnamese.
        let passes = vec![
            "CÔNG TY TNHH Du Lịch và Dịch Vụ Gia Nguyễn\n".to_string()
                + "HÓA ĐƠN GIÁ TRỊ GIA TĂNG\nNgày 06 tháng 12 năm 2021\n"
                + "Tên hàng hóa dịch vụ Đơn vị tính Số lượng Đơn giá Thành tiền\n"
                + "Kem đánh răng Hộp 2 25.000đ 50.000đ\n"
                + "Tổng cộng tiền thanh toán: 50.000\n",
            "CÔNG TY TNHH Du Lịch và Dịch Vụ Gia Nguyễn\n".to_string()
                + "HÓA ĐƠN GIÁ TRỊ GIA TĂNG\nNgày 06 tháng 12 năm 2021\n"
                + "Kem đánh răng Hộp 2 25.000đ 50.000đ\n"
                + "Tổng cộng tiền thanh toán: 50.000\n",
        ];
        let fields = fuse_windows_passes(passes, Some("en-US".into()));
        let ocr_output = format!("{:?}{:?}{}", fields.seller, fields.items, fields.raw_text);
        assert!(
            !ocr_output.chars().any(|ch| !ch.is_ascii()),
            "expected ASCII OCR text without stray accents: {ocr_output}"
        );
        assert_eq!(fields.engine_language.as_deref(), Some("en-US"));
        assert_eq!(
            fields.seller.as_deref(),
            Some("CONG TY TNHH Du Lich va Dich Vu Gia Nguyen")
        );
        assert_eq!(fields.date.as_deref(), Some("2021-12-06"));
        assert_eq!(fields.total_minor, Some(50_000));
        let item = fields.items.first().expect("one item");
        assert!(item.name.contains("Kem danh rang"), "{item:?}");
        assert_eq!(item.quantity.as_deref(), Some("2"));
        assert_eq!(item.unit_price_minor, Some(25_000));
        assert_eq!(item.amount_minor, Some(50_000));

        // A real vi-VN engine keeps its diacritics untouched.
        let fields = fuse_windows_passes(
            vec![
                "CỬA HÀNG MINI MART\nNgày: 14/08/2019\nHóa đơn bán hàng\nTổng: 20.000\n"
                    .to_string(),
                "CỬA HÀNG MINI MART\nNgày: 14/08/2019\nHóa đơn bán hàng\nTổng: 20.000\n"
                    .to_string(),
            ],
            Some("vi-VN".into()),
        );
        assert_eq!(fields.seller.as_deref(), Some("CỬA HÀNG MINI MART"));
    }

    #[test]
    fn reads_weights_and_quantities_with_units() {
        // 1,500 kg is a weight (1.5 kg) even though 1500 would fall inside
        // the VND amount range and could steal the unit-price column.
        let text = "\
CHỢ CÁ
Ngày: 01/02/2026
Tên hàng hóa dịch vụ Don vi tinh So luong Don gia Thanh tien
Cá hồi | kg | 1,500 | 500.000 | 750.000
Tôm sú | kg | 0,914 | 300.000 | 274.200
Rau cải | bó | 2 | 15.000 | 30.000
Tổng: 1.054.200
";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.total_minor, Some(1_054_200));
        assert_eq!(fields.items.len(), 3, "{:?}", fields.items);
        let fish = &fields.items[0];
        assert!(fish.name.contains("Cá hồi"), "{fish:?}");
        assert_eq!(fish.quantity.as_deref(), Some("1,500"));
        assert_eq!(fish.unit_price_minor, Some(500_000));
        assert_eq!(fish.amount_minor, Some(750_000));
        let shrimp = &fields.items[1];
        assert_eq!(shrimp.quantity.as_deref(), Some("0,914"));
        assert_eq!(shrimp.unit_price_minor, Some(300_000));
        assert_eq!(shrimp.amount_minor, Some(274_200));
        let greens = &fields.items[2];
        assert_eq!(greens.quantity.as_deref(), Some("2"));
        assert_eq!(greens.unit_price_minor, Some(15_000));
        assert_eq!(greens.amount_minor, Some(30_000));

        // Units glued to the number and plain-ASCII "d" for đồng (after
        // deaccenting) must still parse as counts/amounts.
        let text = "\
CỬA HÀNG THỰC PHẨM
Ngày: 01/02/2026
Mặt hàng SL Giá T.Tiền
Cá hồi 1,500kg 500.000d 750.000d
Sữa 2x 20.000 40.000
Tổng: 790.000d
";
        let fields = parse_receipt_text(&deaccent_vietnamese(text));
        assert_eq!(fields.total_minor, Some(790_000));
        assert_eq!(fields.items.len(), 2, "{:?}", fields.items);
        assert_eq!(fields.items[0].quantity.as_deref(), Some("1,500"));
        assert_eq!(fields.items[0].unit_price_minor, Some(500_000));
        assert_eq!(fields.items[0].amount_minor, Some(750_000));
        assert_eq!(fields.items[1].quantity.as_deref(), Some("2"));
        assert_eq!(fields.items[1].unit_price_minor, Some(20_000));
        assert_eq!(fields.items[1].amount_minor, Some(40_000));
    }

    #[test]
    fn ignores_phone_and_contact_lines_on_real_ocr_bills() {
        let phone = "ĐT: 0909.7979.01 - 0933.216.246";
        assert!(looks_like_contact_line(
            &collapse_spaces(&fold(phone)),
            phone
        ));
        let ot = "OT: 0909.7979.01 - 0933.216.246 Bani";
        assert!(looks_like_contact_line(&collapse_spaces(&fold(ot)), ot));
        assert!(looks_like_contact_line("SDT 0911586768", "SDT 0911586768"));
        let wifi = "Pass Wifi: 12341234";
        assert!(looks_like_contact_line(&collapse_spaces(&fold(wifi)), wifi));
        let intl = "+84 909 797 901";
        assert!(looks_like_contact_line(&collapse_spaces(&fold(intl)), intl));
        // A short `OT`/`DT` label only counts with a delimiter or phone digits,
        // so deaccented product words are not dropped.
        let ot_cay = "Ớt cay";
        assert!(!looks_like_contact_line(
            &collapse_spaces(&fold(ot_cay)),
            ot_cay
        ));
        assert!(!looks_like_contact_line("OT CAY", "ot cay"));

        // Phone/grouping shapes are never money; real prices are.
        for bad in [
            "0909.7979",
            "0909.7979.01",
            "0933.216.246",
            "60,0001",
            "111800005",
            "123456789",
        ] {
            assert!(!is_plausible_money_token(bad, "VND"), "{bad}");
        }
        for good in ["1286,000", "1.286,50", "4.700.000", "35.000", "50000"] {
            assert!(is_plausible_money_token(good, "VND"), "{good}");
        }
    }

    #[test]
    fn cafe_phuong_bill_ignores_phone_and_infers_total_from_payment() {
        // Real Windows OCR pass of `5C42b1371ee6d0b889f7.jpg` (en-US).
        let cafe = r#"DC: 1037 Phi], Bao Loc,
Dong
OT: 0909.7979.01 - 0933.216.246
HOA DON BAN HANG
Ban A2
Ngay: 11/04/2022 so: 042200273
Thu ngan: thu ngan 2 In luc: 10:04
Gid vao: 10:00 Gid rat 10•.04
, Met hang DVT \ Gia
{Kem thap dm : Kem i 115,000 230,000
2
Da Xay tra xanh ly 60,0001 60,000
1
.cafe_ PHUONG
} HOANG LUA 4 ly 249,000 996,000
T6ng:
Khach dua 1286,000
Th6i Lai
Cam on Qui khach, Hen gap /ai,!
Pass Wifi: 12341234"#;
        let fields = parse_receipt_text(cafe);
        assert_eq!(fields.seller.as_deref(), Some("cafe PHUONG"));
        assert_eq!(fields.date.as_deref(), Some("2022-04-11"));
        assert_eq!(fields.invoice_number.as_deref(), Some("042200273"));
        // Printed total label lost its amount; items sum == Khách đưa.
        assert_eq!(fields.total_minor, Some(1_286_000), "{fields:?}");
        assert_eq!(fields.vat_minor, None);
        assert_eq!(fields.items.len(), 3, "{:?}", fields.items);
        let amounts: Vec<i64> = fields
            .items
            .iter()
            .filter_map(|item| item.amount_minor)
            .collect();
        assert_eq!(amounts, vec![230_000, 60_000, 996_000]);
        assert_eq!(fields.items[0].quantity.as_deref(), Some("2"));
        assert_eq!(fields.items[0].unit_price_minor, Some(115_000));
        assert_eq!(fields.items[1].quantity.as_deref(), Some("1"));
        assert_eq!(fields.items[1].unit_price_minor, Some(60_000));
        assert!(
            !fields.items[1].name.chars().any(|ch| ch.is_ascii_digit()),
            "{:?}",
            fields.items[1]
        );
        assert_eq!(fields.items[2].quantity.as_deref(), Some("4"));
        assert_eq!(fields.items[2].unit_price_minor, Some(249_000));
        assert!(
            fields.items[2].name.contains("cafe PHUONG"),
            "{:?}",
            fields.items[2]
        );
        for item in &fields.items {
            let text = format!("{} {}", item.name, item.raw);
            assert!(
                !text.contains("909")
                    && !text.contains("933")
                    && !text.contains("7979")
                    && !text.contains("Pass Wifi")
                    && !text.contains("12341234"),
                "phone/wifi leaked into item: {item:?}"
            );
        }
        assert!(
            fields
                .warnings
                .iter()
                .any(|warning| warning.contains("chưa đọc trực tiếp")),
            "{:?}",
            fields.warnings
        );
    }

    #[test]
    fn fuses_multipass_cafe_items_and_total() {
        // Earlier raw pass has a garbage pending name and comma-mangled paid
        // line; the later pass has clean `cafe PHUONG` + `KHACH DUA`. Equal
        // item scores must keep the later (stronger preprocessed) pass.
        let pass0 = r#"DC: 1037 Tran Phu, Bao Loc,
Dong
OT: 0909.7979.01 - 0933.216.246 Bani
HOA DON BAN HANG
Ban A2
Ngay: 11/04/2022 so: 042200273
Thu ngan: thu ngan 2 In luc: 10:04
Gid vao: 10:00 Gid ra•. 10•.04
, Met hang SL DVT Gia - If Gen
Kem thap cam Kem 115,000 230,000
2
DS xay tra xanh ly 60,000 60,000
1
: caw -AAi-Foia-
HOANG LUA 4 249,000 996,000
Tdng:
Khach dua ,112861000
Th6i Lai
Cam on Qu/ khach. Hen gap /pi.!
Pass Wifi: 12341234"#;
        let pass4 = r#"DC: 1037 Phi], Bao Loc,
Dong
OT: 0909.7979.01 - 0933.216.246
HOA DON BAN HANG
Ban A2
Ngay: 11/04/2022 so: 042200273
Thu ngan: thu ngan 2 In luc: 10:04
Gid vao: 10:00 Gid rat 10•.04
, Met hang DVT \ Gia
{Kem thap dm : Kem i 115,000 230,000
2
Da Xay tra xanh ly 60,0001 60,000
1
.cafe_ PHUONG
} HOANG LUA 4 ly 249,000 996,000
T6ng:
Khach dua 1286,000
Th6i Lai
Cam on Qui khach, Hen gap /ai,!
Pass Wifi: 12341234"#;
        let fields = fuse_receipt_texts(&[pass0.to_string(), pass4.to_string()]);
        assert_eq!(fields.seller.as_deref(), Some("cafe PHUONG"));
        assert_eq!(fields.total_minor, Some(1_286_000));
        assert_eq!(fields.items.len(), 3, "{:?}", fields.items);
        assert_eq!(fields.items[2].name, "cafe PHUONG HOANG LUA");
        assert_eq!(fields.items[2].quantity.as_deref(), Some("4"));
        assert_eq!(fields.items[2].unit_price_minor, Some(249_000));
        assert_eq!(fields.items[2].amount_minor, Some(996_000));
    }

    #[test]
    fn mota_cafe_ignores_phone_subtotal_and_reads_percent_discount() {
        // Real Windows OCR pass of `images (1).jpg` (en-US): phone number alone
        // on a line, split price `3S.ooo`, `Tian 95.000` subtotal (not an item),
        // `Giam 10%: 10.000` discount and `Tdng: 85.000` total.
        let mota = r#"MOTA CAFE
272 HA HUY TAp - TP. HA TiNH
0911586768
HOA DON BAN HANG
Ngay 17/11/18 s6: 111800005
BAN 02
Thu ngan: Administrator
In /ac: 17:17
Gid vao: 17:17 Gid ra: 17:17
Mot hang SL Gia T
Got-a-kiwi
Green Tea 1 35.000
3S.ooo
(Tra Kiwi)
Fra vi 1 30.000 30.000
hot de
Tra vi 1 30.000 30.000
phec ban tir
Tian 95.000
Giam 10%: 10.000
Tdng: 85.000
Cam 0b Qu' khach. Hp,o gap"#;
        let fields = parse_receipt_text(mota);
        assert_eq!(fields.seller.as_deref(), Some("MOTA CAFE"));
        assert_eq!(fields.date.as_deref(), Some("2018-11-17"));
        assert_eq!(fields.invoice_number.as_deref(), Some("111800005"));
        assert_eq!(fields.total_minor, Some(85_000), "{fields:?}");
        assert_eq!(fields.discount_minor, Some(10_000));
        assert_eq!(fields.vat_minor, None);
        assert_eq!(fields.items.len(), 3, "{:?}", fields.items);
        let first = &fields.items[0];
        assert!(
            first.name.contains("Green Tea") && first.name.contains("(Tra Kiwi)"),
            "{first:?}"
        );
        assert_eq!(first.quantity.as_deref(), Some("1"));
        assert_eq!(first.unit_price_minor, Some(35_000));
        assert_eq!(first.amount_minor, Some(35_000));
        assert_eq!(fields.items[1].name, "Fra vi");
        assert_eq!(fields.items[1].quantity.as_deref(), Some("1"));
        assert_eq!(fields.items[1].unit_price_minor, Some(30_000));
        assert_eq!(fields.items[1].amount_minor, Some(30_000));
        assert_eq!(fields.items[2].name, "hot de Tra vi");
        assert_eq!(fields.items[2].amount_minor, Some(30_000));
        assert_eq!(
            fields
                .items
                .iter()
                .filter_map(|item| item.amount_minor)
                .sum::<i64>(),
            95_000
        );
        assert!(fields.items.iter().all(|item| {
            !item.raw.contains("0911586768")
                && !item.raw.contains("Tian")
                && !item.raw.contains("Giam")
                && !item.name.contains("0911586768")
        }));
        assert!(
            !fields
                .warnings
                .iter()
                .any(|warning| warning.contains("chưa đọc trực tiếp")),
            "total is printed directly: {:?}",
            fields.warnings
        );
    }

    #[test]
    fn gibberish_names_are_penalized_but_clean_vietnamese_names_are_not() {
        for clean in [
            "Gold Kiwi Green Tea (Tra Kiwi)",
            "Trà sữa vị",
            "Hạt dẻ Trà vị",
            "Highlands Coffee",
            "Starbucks Latte",
            "Cà phê sữa đá",
            "Trà sữa trân châu đường đen",
            "Bánh mì thịt nướng",
            "Cơm gà xối mỡ",
            "Combo 1",
        ] {
            assert_eq!(name_gibberish_penalty(clean), 0, "{clean}");
        }
        for junk in [
            "Gold Kiwi ; Green Tea (Tra Kiwi) of eewawteteditsnsnn aman",
            "hatde fanaa spon nn nnn en fawn wenn nae Tra sữa vi phúc bồn từ 30. \"ah",
        ] {
            let penalty = name_gibberish_penalty(junk);
            assert!(penalty >= 12, "{junk}: {penalty}");
        }
    }

    #[test]
    fn prefers_clean_windows_parse_over_tesseract_with_gibberish_items() {
        // Regression for the installed-pack screenshots on `MOTA CAFE`: the
        // Tesseract parse had the right seller/date/total and three rows with
        // the right amounts, but the product names were OCR gibberish. It must
        // not beat the clean Windows OCR parse on a tie in parsed fields.
        let tesseract_text = r#"MOTA CAFE
272 HÀ HUY TẬP - TP. HA TĨNH
0911586768
HOA DON BAN HANG
Ngay 17/11/18 Sổ: 111800005
Gold Kiwi ; Green Tea (Tra Kiwi) of eewawteteditsnsnn aman 1 35.000 35.000
Tra sta vi + 1 30.000 30.000
hatde fanaa spon nn nnn en fawn wenn nae Tra sữa vi | phúc bồn từ 1 30. "ah 1 30.000 30.000
Tiền hàng: 95.000
Giảm 10%: 10.000
Tổng: 85.000
"#;
        let mut tesseract = parse_receipt_text(tesseract_text);
        tesseract.engine_language = Some("vi-VN (Tesseract)".into());
        assert_eq!(tesseract.seller.as_deref(), Some("MOTA CAFE"), "{tesseract:?}");
        assert_eq!(tesseract.total_minor, Some(85_000), "{tesseract:?}");
        assert_eq!(tesseract.discount_minor, Some(10_000), "{tesseract:?}");
        assert_eq!(tesseract.items.len(), 3, "{:?}", tesseract.items);
        assert_eq!(items_total_is_consistent(&tesseract), Some(true));

        let windows_text = r#"MOTA CAFE
272 HA HUY TAp - TP. HA TiNH
0911586768
HOA DON BAN HANG
Ngay 17/11/18 s6: 111800005
BAN 02
Thu ngan: Administrator
Mot hang SL Gia T
Got-a-kiwi
Green Tea 1 35.000
3S.ooo
(Tra Kiwi)
Fra vi 1 30.000 30.000
hot de
Tra vi 1 30.000 30.000
Tian 95.000
Giam 10%: 10.000
Tdng: 85.000
"#;
        let mut windows = parse_receipt_text(windows_text);
        windows.engine_language = Some("en-US".into());
        assert_eq!(windows.total_minor, Some(85_000), "{windows:?}");
        assert_eq!(windows.discount_minor, Some(10_000), "{windows:?}");
        assert_eq!(windows.items.len(), 3, "{:?}", windows.items);
        assert_eq!(items_total_is_consistent(&windows), Some(true));
        assert!(
            receipt_quality(&windows) > receipt_quality(&tesseract),
            "windows={} tesseract={} windows_items={:?} tesseract_items={:?}",
            receipt_quality(&windows),
            receipt_quality(&tesseract),
            windows.items,
            tesseract.items
        );

        let chosen = prefer_receipt(tesseract, windows);
        assert_eq!(chosen.engine_language.as_deref(), Some("en-US"));
        assert_eq!(chosen.total_minor, Some(85_000));
        assert_eq!(chosen.discount_minor, Some(10_000));
        assert_eq!(chosen.items.len(), 3, "{:?}", chosen.items);
        assert_eq!(chosen.items[0].name, "Got-a-kiwi Green Tea (Tra Kiwi)");
        assert_eq!(chosen.items[1].name, "Fra vi");
        assert!(chosen.items[2].name.contains("Tra vi"), "{:?}", chosen.items[2]);
        assert!(
            chosen
                .warnings
                .first()
                .is_some_and(|warning| warning.contains("đã dùng Windows OCR")),
            "{:?}",
            chosen.warnings
        );
    }

    #[test]
    fn prefers_consistent_windows_parse_over_tesseract_extra_item() {
        // Real `enhanced-psm4` Tesseract pass of `images (1).jpg`: total and
        // discount are right, but it reads 4 rows (35k + 3 x 30k = 125k)
        // instead of the printed 95k subtotal (35k + 2 x 30k).
        let tesseract_text = r#"MOTA CAFE
272 HÀ HUY TẬP - TP. HA TĨNH
0911586768
HOA DON BAN HANG
Ngay 17/11/18 Sổ: 111800005
(Mat hàng | SL| Giá |T tiền |
' Gold Kiwi
Green Tea 1| 35.000 35.000
ee 9 Scien pctorgbtnind chet meter
| Tra sữa vị 1} 30.000 30.000
| Trà sữa vị 1| 30.000
i phúc bồn tứ H 30.000
Tiên hàng: 95.000
Giam 10%: 10.000
Téng: | 85.000
"#;
        let mut tesseract = parse_receipt_text(tesseract_text);
        tesseract.engine_language = Some("vi-VN (Tesseract)".into());
        assert_eq!(tesseract.total_minor, Some(85_000), "{tesseract:?}");
        assert_eq!(tesseract.discount_minor, Some(10_000));
        assert_eq!(tesseract.items.len(), 4, "{:?}", tesseract.items);
        assert_eq!(items_total_is_consistent(&tesseract), Some(false));

        // Real deaccented Windows OCR parse: 3 clean rows summing to 95k.
        let windows_text = r#"MOTA CAFE
272 HA HUY TAp - TP. HA TiNH
0911586768
HOA DON BAN HANG
Ngay 17/11/18 s6: 111800005
BAN 02
Thu ngan: Administrator
In /ac: 17:17
Gid vao: 17:17 Gid ra: 17:17
Mot hang SL Gia T
Got-a-kiwi
Green Tea 1 35.000
3S.ooo
(Tra Kiwi)
Fra vi 1 30.000 30.000
hot de
Tra vi 1 30.000 30.000
phec ban tir
Tian 95.000
Giam 10%: 10.000
Tdng: 85.000
Cam 0b Qu' khach. Hp,o gap"#;
        let mut windows = parse_receipt_text(windows_text);
        windows.engine_language = Some("en-US".into());
        assert_eq!(windows.total_minor, Some(85_000));
        assert_eq!(windows.discount_minor, Some(10_000));
        assert_eq!(windows.items.len(), 3, "{:?}", windows.items);
        assert_eq!(items_total_is_consistent(&windows), Some(true));
        assert!(
            receipt_quality(&windows) > receipt_quality(&tesseract),
            "windows={} tesseract={}",
            receipt_quality(&windows),
            receipt_quality(&tesseract)
        );

        let chosen = prefer_receipt(tesseract, windows);
        assert_eq!(chosen.engine_language.as_deref(), Some("en-US"));
        assert_eq!(chosen.total_minor, Some(85_000));
        assert_eq!(chosen.discount_minor, Some(10_000));
        assert_eq!(chosen.items.len(), 3, "{:?}", chosen.items);
        assert_eq!(chosen.items[0].name, "Got-a-kiwi Green Tea (Tra Kiwi)");
        assert!(
            chosen
                .warnings
                .first()
                .is_some_and(|warning| warning.contains("đã dùng Windows OCR")),
            "{:?}",
            chosen.warnings
        );
    }

    #[test]
    fn prefers_vietnamese_tesseract_parse_on_tie() {
        let text = "CỬA HÀNG MINI MART\nNgày: 14/08/2019\nTổng: 20.000\n";
        let mut tesseract = parse_receipt_text(text);
        tesseract.engine_language = Some("vi-VN (Tesseract)".into());
        let mut windows = parse_receipt_text(&deaccent_vietnamese(text));
        windows.engine_language = Some("en-US".into());
        assert!(receipt_quality(&tesseract) >= receipt_quality(&windows));

        let chosen = prefer_receipt(tesseract, windows);
        assert_eq!(chosen.engine_language.as_deref(), Some("vi-VN (Tesseract)"));
        assert_eq!(chosen.seller.as_deref(), Some("CỬA HÀNG MINI MART"));
        assert_eq!(chosen.date.as_deref(), Some("2019-08-14"));
        assert_eq!(chosen.total_minor, Some(20_000));
    }

    #[test]
    fn fused_currency_ignores_one_pass_misreading_a_digit_as_dollar() {
        // Real `images (4).jpg` Tesseract passes: one enhanced pass turns
        // `870,000` into `$70,000`; the other passes stay VND. Fusing must
        // keep VND (6,479,000), not reinterpret it as 647,900,000 USD cents.
        let clean = "Công ty TNHH Công Nghệ\nHÓA ĐƠN BÁN HÀNG\nNgày: 07/11/2022\nTổng: 6,479,000\nKhách đưa 6,479,000\n";
        let noisy = "Công ty TNHH Công Nghệ\nHÓA ĐƠN BÁN HÀNG\nNgày: 07/11/2022\nLÁO ĐA MAN ' cal} 870,000 | $70,000\nTổng: 6,479,000\nKhách đưa 6,479,000\n";
        let fields = fuse_receipt_texts(&[
            clean.to_string(),
            noisy.to_string(),
            clean.to_string(),
            noisy.to_string(),
            clean.to_string(),
        ]);
        assert_eq!(fields.currency, "VND");
        assert_eq!(fields.total_minor, Some(6_479_000), "{fields:?}");
        assert!(!fields.raw_text.is_empty());
    }

    #[test]
    fn fuse_trims_trailing_summary_row_when_remaining_items_match_total() {
        // Real Bách Hóa Xanh passes: one pass reads 8 named rows plus a
        // trailing summary line as a 9th item (`Eng ttn; — 181854`), while
        // another pass reads the 8 rows cleanly. The trailing row must be
        // dropped once the remaining rows add up to the total.
        let with_extra = "BÁCH HÓA XANH\nPHIẾU THANH TOÁN\nMặt hàng SL Giá T.Tiền\nĐÙI TỎI GÀ NHẬP KHẨU\n0.87 80,000 69,600\nNGO GAI-RAU OM\n0.058 50,000 2,900\nTổng tiền hàng 72,500\nEng ttn; — 71,500\n";
        let clean = "BÁCH HÓA XANH\nPHIẾU THANH TOÁN\nMặt hàng SL Giá T.Tiền\nĐÙI TỎI GÀ NHẬP KHẨU\n0.87 80,000 69,600\nNGO GAI-RAU OM\n0.058 50,000 2,900\nTổng tiền hàng 72,500\n";
        let fields = fuse_receipt_texts(&[with_extra.to_string(), clean.to_string()]);
        assert_eq!(fields.total_minor, Some(72_500), "{fields:?}");
        assert_eq!(fields.items.len(), 2, "{:?}", fields.items);
        assert_eq!(fields.items[0].name, "ĐÙI TỎI GÀ NHẬP KHẨU");
        assert_eq!(fields.items[1].name, "NGO GAI-RAU OM");
        assert!(!fields.items.iter().any(|item| item.name.contains("Eng")));
        assert_eq!(items_total_is_consistent(&fields), Some(true));
    }

    #[test]
    fn fuse_does_not_trim_a_real_product_row_to_fit_total() {
        // `MOTA CAFE` Tesseract pass reads 4 rows (35k + 3 x 30k = 125k)
        // against a 95k subtotal / 95k after discount. Dropping the last 30k
        // would make the arithmetic match, but that row is a product, not a
        // summary line (far below half the subtotal), so it must not be trimmed.
        let over = "MOTA CAFE\nHÓA ĐƠN BÁN HÀNG\nNgày 17/11/18 Số: 111800005\nGreen Tea 1 35.000 35.000\nTrà sữa vị 1 30.000 30.000\nTrà sữa vị 1 30.000 30.000\nTrà sữa vị 1 30.000 30.000\nTiền hàng: 95.000\nGiảm 10%: 10.000\nTổng: 85.000\n";
        let clean = "MOTA CAFE\nHÓA ĐƠN BÁN HÀNG\nNgày 17/11/18 Số: 111800005\nGreen Tea 1 35.000 35.000\nTrà sữa vị 1 30.000 30.000\nTrà sữa vị 1 30.000 30.000\nTiền hàng: 95.000\nGiảm 10%: 10.000\nTổng: 85.000\n";
        let over_fields = parse_receipt_text_in(over, "VND");
        assert_eq!(over_fields.items.len(), 4, "{:?}", over_fields.items);
        assert_eq!(items_total_is_consistent(&over_fields), Some(false));

        let fields = fuse_receipt_texts(&[over.to_string(), clean.to_string()]);
        assert_eq!(fields.total_minor, Some(85_000), "{fields:?}");
        assert_eq!(fields.discount_minor, Some(10_000));
        assert_eq!(fields.items.len(), 3, "{:?}", fields.items);
        assert_eq!(items_total_is_consistent(&fields), Some(true));
    }

    #[test]
    fn seller_skips_customer_and_table_header_lines() {
        // Real `images (2).jpg` Tesseract output: the customer name and the
        // item table header (with `|`) must not be returned as the seller.
        let text = "HOA DON BAN HANG\nKhách hàng: C Thúy\nMột hàng | si T. Tiên.\nNgày 14/08/19\nTổng: 1.710.000\n";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.seller, None, "{fields:?}");
        assert_eq!(fields.total_minor, Some(1_710_000));
    }

    #[test]
    fn card_payment_line_ends_item_table_and_is_not_an_item() {
        // `Tiền cà thẻ` arrives when no total row is read yet; it is a payment
        // summary, not a product row, and must end the item table.
        let text = "BÁCH HÓA XANH\nPHIẾU THANH TOÁN\nMặt hàng SL Giá T.Tiền\nĐÙI TỎI GÀ NHẬP KHẨU\n0.87 80,000 69,600\nTiền cà thẻ: 69,600\nThanh toán: 0\n";
        let fields = parse_receipt_text(text);
        assert_eq!(fields.items.len(), 1, "{:?}", fields.items);
        assert_eq!(fields.items[0].name, "ĐÙI TỎI GÀ NHẬP KHẨU");
        assert_eq!(fields.items[0].amount_minor, Some(69_600));
        assert!(
            !fields
                .items
                .iter()
                .any(|item| item.raw.contains("Tiền cà thẻ"))
        );
    }
}
