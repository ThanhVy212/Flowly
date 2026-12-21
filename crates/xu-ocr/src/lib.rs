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

pub mod tesseract;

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
/// A Vietnamese-capable Tesseract pack wins over the built-in engine; when
/// Tesseract fails, Windows OCR is used as a fallback with a warning.
pub fn read_receipt(path: &Path) -> Result<ReceiptFields> {
    if let Some(engine) = tesseract::active() {
        match tesseract::recognize(&engine, path) {
            Ok((text, language)) => {
                let mut fields = parse_receipt_text(&text);
                fields.raw_text = text;
                fields.engine_language = Some(language);
                return Ok(fields);
            }
            Err(error) => {
                let mut fields = read_receipt_windows(path)?;
                fields.warnings.push(format!(
                    "Tesseract không chạy được ({}); đã dùng Windows OCR.",
                    format!("{error:#}")
                ));
                return Ok(fields);
            }
        }
    }
    read_receipt_windows(path)
}

#[cfg(windows)]
fn read_receipt_windows(path: &Path) -> Result<ReceiptFields> {
    let (text, language) = win::recognize(path)?;
    let mut fields = parse_receipt_text(&text);
    fields.raw_text = text;
    fields.engine_language = language;
    if let Some(lang) = &fields.engine_language {
        if !lang.to_ascii_lowercase().starts_with("vi") {
            fields.warnings.push(format!(
                "Windows OCR không có gói tiếng Việt; đang dùng {lang}. Số/ngày có thể đọc được nhưng dấu tiếng Việt có thể sai — hãy kiểm tra và sửa tay, hoặc cài gói OCR tiếng Việt (Tesseract) trong Cài đặt."
            ));
        }
    }
    Ok(fields)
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
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let mut warnings = Vec::new();

    let seller = find_seller(&lines);
    let date = find_date(&lines);
    let currency = detect_currency(text).to_string();
    let total_minor = find_total(&lines, &currency);
    let vat_minor = find_vat(&lines, total_minor, &currency);
    let invoice_number = find_invoice_number(&lines);
    let items = find_items(&lines, &currency);

    if seller.is_none() {
        warnings.push("Không đọc được tên người bán — nhập tay nếu cần.".into());
    }
    if date.is_none() {
        warnings.push("Không đọc được ngày — kiểm tra lại.".into());
    }
    if total_minor.is_none() {
        warnings.push("Không đọc được tổng tiền — nhập tay.".into());
    }

    ReceiptFields {
        seller,
        date,
        invoice_number,
        total_minor,
        vat_minor,
        items,
        currency,
        raw_text: text.to_string(),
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
    let upper = fold(text);
    if upper.contains("CNY")
        || upper.contains("RMB")
        || upper.contains('¥')
        || upper.contains('￥')
        || upper.contains("元")
        || upper.contains("人民币")
    {
        "CNY"
    } else if upper.contains("USD")
        || upper.contains("US$")
        // A lone "$" is often a misread "Số" (e.g. "$0: HD01"); require an
        // actual two-digit amount such as "$10" or "$10.00".
        || DOLLARS
            .get_or_init(|| Regex::new(r"\$\s*\d[\d.,]*\d").expect("static dollar regex"))
            .is_match(&upper)
    {
        "USD"
    } else {
        "VND"
    }
}

fn find_seller(lines: &[&str]) -> Option<String> {
    const SELLER_HINTS: [&str; 14] = [
        "SHOP", "CAFE", "COFFEE", "MART", "STORE", "CUA HANG", "SIEU THI", "TNHH", "CONG TY",
        "NHA HANG", "BAKERY", "BACH HOA", "KEKO", "KARAOKE",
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
    // Brand lines such as "NANA SHOP - HÀNG XÁCH TAY" sit below the print
    // header, so look for a shop keyword before falling back to the first line.
    for line in lines.iter().take(15) {
        let folded = fold(line);
        if folded.contains("HOA DON") || folded.contains("PHIEU THANH TOAN") {
            continue;
        }
        if SELLER_HINTS.iter().any(|hint| folded.contains(hint)) && plausibly_seller(line) {
            return Some(collapse_spaces(line.trim_matches(|ch: char| {
                ch == '*' || ch == '-' || ch.is_whitespace()
            })));
        }
    }
    for line in lines.iter().take(8) {
        let folded = fold(line);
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
            || folded.contains("MAT HANG")
            || folded.contains("T.TIEN")
            || folded.contains("T TIEN")
            || folded.contains("DON GIA")
            || folded.contains("SO LUONG")
            || folded.contains("GIA BAN")
            || (folded.contains("VAT") && folded.contains("TIEN"))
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
        {
            continue;
        }
        let letters = line.chars().filter(|ch| ch.is_alphabetic()).count();
        let trimmed = line.trim_matches(|ch: char| ch == '*' || ch == '-' || ch.is_whitespace());
        if letters >= 3 && trimmed.chars().count() >= 3 && trimmed.chars().count() <= 80 {
            return Some(collapse_spaces(trimmed));
        }
    }
    None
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
    ]
    .iter()
    .any(|needle| folded.contains(needle))
    {
        return false;
    }
    let letters = line.chars().filter(|ch| ch.is_alphabetic()).count();
    let trimmed = line.trim_matches(|ch: char| ch == '*' || ch == '-' || ch.is_whitespace());
    letters >= 3 && trimmed.chars().count() >= 3 && trimmed.chars().count() <= 80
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

fn find_date(lines: &[&str]) -> Option<String> {
    let re = Regex::new(r"(\d{1,2})\s*[/.\-]\s*(\d{1,2})\s*[/.\-]\s*(\d{2,4})").ok()?;
    let max_year = current_year() + 1;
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
            if !(1..=31).contains(&day)
                || !(1..=12).contains(&month)
                || !(1990..=max_year).contains(&year)
            {
                continue;
            }
            let value = format!("{year:04}-{month:02}-{day:02}");
            if folded.contains("NGAY") || folded.contains("DATE") {
                return Some(value);
            }
            if fallback.is_none() {
                fallback = Some(value);
            }
        }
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
fn normalize_amount_spacing(line: &str) -> String {
    static SEP_GAP: OnceLock<Regex> = OnceLock::new();
    static BULLET: OnceLock<Regex> = OnceLock::new();
    static GROUP_GAP: OnceLock<Regex> = OnceLock::new();
    let separated = SEP_GAP
        .get_or_init(|| Regex::new(r"(\d)\s*([.,])\s*(\d)").expect("static separator regex"))
        .replace_all(line, "$1$2$3")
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
    let re = Regex::new(r"-?\d[\d.,]*\d|-?\d").expect("static number regex");
    re.find_iter(line)
        .filter_map(|m| parse_number_for(m.as_str(), currency))
        .collect()
}

fn numbers_in_amount_line(line: &str, currency: &str) -> Vec<i64> {
    numbers_in(&normalize_amount_spacing(line), currency)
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
fn looks_like_amount_line(line: &str) -> bool {
    let normalized = normalize_amount_spacing(line);
    let folded = fold(&normalized);
    let trimmed = folded.trim();
    let mut body = trimmed.trim_start_matches('(').trim_end_matches(')').trim();
    for suffix in ["VND", "USD", "CNY", "DONG", "DD", "D"] {
        if body.ends_with(suffix) {
            body = body[..body.len() - suffix.len()].trim_end();
            break;
        }
    }
    !body.is_empty()
        && body.chars().any(|ch| ch.is_ascii_digit())
        && body.chars().all(|ch| {
            ch.is_ascii_digit()
                || matches!(
                    ch,
                    '.' | ',' | ' ' | '-' | '+' | '(' | ')' | '$' | '¥' | '₫'
                )
        })
}

fn total_candidate(lines: &[&str], currency: &str) -> Option<(i64, i32)> {
    let mut best: Option<(i32, i64)> = None;
    let range = total_range(currency);
    for (index, line) in lines.iter().enumerate() {
        let folded = fold(line);
        let Some(priority) = total_priority(&folded) else {
            continue;
        };
        let mut values = numbers_in_amount_line(line, currency);
        if values.is_empty() {
            if let Some(next) = lines.get(index + 1) {
                if looks_like_amount_line(next) {
                    values = numbers_in(&normalize_amount_spacing(next), currency);
                }
            }
        }
        let Some(value) = values.into_iter().filter(|v| range.contains(v)).max() else {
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

/// Total found in `text` plus the confidence of the label that matched it.
pub(crate) fn total_confidence(text: &str) -> Option<(i64, i32)> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let currency = detect_currency(text);
    total_candidate(&lines, currency)
}

/// Match total labels tolerating the character swaps Windows OCR makes when
/// Vietnamese diacritics are missing: `Tổng` often arrives as `T6nq`, `T0ng`
/// or `T ng`, and `toán` as `t0an`.
fn total_priority(folded: &str) -> Option<i32> {
    static PATTERNS: OnceLock<Vec<(Regex, i32)>> = OnceLock::new();
    static DENY: OnceLock<Vec<Regex>> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        [
            (r"T\s*[O0Q6E8B]?\s*[NA][GQ]\s*C[O0Q6E8B]?\s*[NA][GQ]", 100),
            (r"GRAND\s*TOTAL", 100),
            (r"T\s*[O0Q6E8B]?\s*[NA][GQ]\s*THANH\s*T[O0Q6E8B]AN", 96),
            (r"T\s*[O0Q6E8B]?\s*[NA][GQ]\s*TI[O0Q6E8B]N", 92),
            (r"TIEN\s*KHACH\s*,?\s*TRA", 88),
            (r"THANH\s*T[O0Q6E8B]AN", 84),
            (r"T\s*[O0Q6E8B]?\s*[NA][GQ]", 76),
            (r"TOTAL", 72),
            (r"THANH\s*TI[O0Q6E8B]N", 60),
        ]
        .iter()
        .map(|(pattern, priority)| (Regex::new(pattern).expect("static total regex"), *priority))
        .collect()
    });
    let deny = DENY.get_or_init(|| {
        [
            r"T\s*[O0Q6E8B]?\s*[NA][GQ]\s*SL",
            r"T\s*[O0Q6E8B]?\s*[NA][GQ]\s*S[O0Q6]\s*LU",
            r"T\s*[O0Q6E8B]?\s*[NA][GQ]\s*M[O0Q6]N",
            r"T\s*[O0Q6E8B]?\s*[NA][GQ]\s*C[O0Q6E8B]?\s*[NA][GQ]\s*TY",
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

fn find_vat(lines: &[&str], total: Option<i64>, currency: &str) -> Option<i64> {
    let mut candidate = None;
    for (index, line) in lines.iter().enumerate() {
        let folded = fold(line);
        if !(folded.contains("VAT") || folded.contains("THUE GTGT") || folded.contains("GTGT")) {
            continue;
        }
        // A table column such as "1 14.000 (VAT: 14.000" is an item price,
        // not the VAT amount of the whole receipt.
        if folded.contains("(VAT") || folded.contains("(GTGT") {
            continue;
        }
        let values = numbers_in_amount_line(line, currency);
        // "VAT 10%" is a rate, not an amount. If the line also prints an
        // amount, numbers_in() sees both; reject the percentage-looking value.
        let value = values.into_iter().filter(|value| *value > 0).find(|value| {
            let text = value.to_string();
            !folded.contains(&format!("{text}%")) && !(text.len() <= 2 && *value <= 20)
        });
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
            if let Some(value) = numbers_in_amount_line(next, currency)
                .into_iter()
                .find(|value| *value > 0)
            {
                candidate = Some(value);
            }
        }
    }
    // VAT is only meaningful relative to a known total; without one the label
    // may sit on a line full of order codes, so report nothing instead of a
    // guessed amount that would leak into the VAT report.
    match (candidate, total) {
        (Some(vat), Some(total)) if vat > 0 && vat <= total => Some(vat),
        _ => None,
    }
}

fn find_invoice_number(lines: &[&str]) -> Option<String> {
    let re = Regex::new(
        r"(?:SO HOA DON|SO HD|SO CT|SO PHIEU|INVOICE|BILL NO|S[O0Q6]\s*[:#])\s*[:#]?\s*([A-Z0-9][A-Z0-9./-]{3,})",
    )
    .ok()?;
    // "Số CT:" on Bách Hóa Xanh receipts can arrive as "CT, OV..." at the
    // start of its own line.
    let ct_re = Regex::new(r"^C[TO]\s*[,.:#-]?\s*([A-Z0-9][A-Z0-9./-]{5,})").ok()?;
    let date_like = Regex::new(r"^\d{1,2}[/.-]\d{1,2}[/.-]\d{2,4}$").ok()?;
    for line in lines.iter().take(16) {
        let folded = fold(line);
        let mut candidates = Vec::new();
        for cap in re.captures_iter(&folded) {
            candidates.push(cap[1].to_string());
        }
        if let Some(cap) = ct_re.captures(&folded) {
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
    None
}

fn is_item_header(folded: &str) -> bool {
    folded.contains("MAT HANG")
        || folded.contains("MET HANG")
        || folded.contains("TEN HANG")
        || folded.contains("HANG HOA")
        || folded.contains("SAN PHAM")
        || folded.contains("DON GIA")
        || folded.contains("GIA BAN")
        || folded.contains("D.GIA")
        || (folded.contains(" SL") && folded.contains("GIA"))
        || (folded.contains("THANH TIEN") && folded.contains("SL"))
}

fn is_item_end(folded: &str) -> bool {
    if total_priority(folded).is_some() {
        return true;
    }
    if folded.contains("(VAT") {
        // Bách Hóa Xanh prints `(VAT)` as a price-column label on every item
        // row; it is not a receipt-level VAT summary.
        return false;
    }
    const END_HINTS: [&str; 28] = [
        "TONG",
        "TOTAL",
        "THANH TOAN",
        "TIEN KHACH",
        "KHACH DUA",
        "KHACH TRA",
        "TIEN THUA",
        "TIEN THOI",
        "THOI LAI",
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
        "HOA DON",
        "PHIEU",
        "INVOICE",
        "BILL NO",
        "CAM ON",
        "HEN GAP",
        "POWERED",
        "WWW.",
        "HTTP",
    ];
    END_HINTS.iter().any(|hint| folded.contains(hint))
}

fn is_item_noise(folded: &str, line: &str) -> bool {
    if date_like_re().is_match(line) || time_like_re().is_match(line) {
        return true;
    }
    let trimmed = folded.trim();
    const NOISE_STARTS: [&str; 17] = [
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
        "EMAIL",
        "WEBSITE",
        "TEL",
        "FAX",
        "PASS",
        "WIFI",
        "SO :",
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
        Regex::new(r"\d{1,2}\s*[/-]\s*\d{1,2}\s*[/-]\s*\d{2,4}").expect("item date regex")
    })
}

fn time_like_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b\d{1,2}\s*:\s*\d{2}\b").expect("item time regex"))
}

fn plausible_number_token(text: &str, start: usize, end: usize) -> bool {
    if text[..start]
        .chars()
        .next_back()
        .is_some_and(|ch| ch.is_ascii_alphabetic())
    {
        return false;
    }
    if let Some(after) = text[end..].chars().next() {
        if after.is_ascii_alphabetic() {
            let rest: String = text[end..].chars().take(4).collect();
            let upper = rest.to_ascii_uppercase();
            if !["VND", "USD", "CNY", "DONG", "DD"]
                .iter()
                .any(|suffix| upper.starts_with(suffix))
            {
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

#[derive(Debug)]
struct ItemToken {
    raw: String,
    start: usize,
    value: i64,
    is_money: bool,
}

fn parse_item_line(line: &str, currency: &str, in_items: bool) -> Option<ReceiptItem> {
    let original = line.trim();
    if original.is_empty() || original.contains('%') {
        return None;
    }
    let normalized = normalize_amount_spacing(original);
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
        let is_money = value > 0 && range.contains(&value);
        tokens.push(ItemToken {
            raw,
            start: found.start(),
            value,
            is_money,
        });
    }

    let money_indexes: Vec<usize> = tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| token.is_money)
        .map(|(index, _)| index)
        .collect();
    let money_count = money_indexes.len();
    if money_count == 0 || (money_count == 1 && !in_items) {
        return None;
    }

    let first_money_index = money_indexes[0];
    let first_money_start = tokens[first_money_index].start;
    let quantity_token = tokens[..first_money_index].iter().rev().find(|token| {
        !token.is_money && parse_quantity(&token.raw).is_some_and(|quantity| quantity <= 1_000.0)
    });
    let name_end = quantity_token
        .map(|token| token.start)
        .unwrap_or(first_money_start);
    let name = collapse_spaces(normalized[..name_end].trim().trim_matches(|ch: char| {
        matches!(ch, ':' | '|' | '-' | '*' | '.' | ',' | ';') || ch.is_whitespace()
    }));

    if money_count == 1 && name.chars().filter(|ch| ch.is_alphabetic()).count() < 2 {
        return None;
    }

    let (unit_price_minor, amount_minor) = if money_count >= 2 {
        let unit = tokens[money_indexes[money_count - 2]].value;
        let amount = tokens[money_indexes[money_count - 1]].value;
        (Some(unit), Some(amount))
    } else {
        (None, Some(tokens[money_indexes[0]].value))
    };

    Some(ReceiptItem {
        name,
        quantity: quantity_token.map(|token| token.raw.clone()),
        unit_price_minor,
        amount_minor,
        vat_minor: None,
        raw: original.to_string(),
    })
}

/// Read expense lines from the items table of a receipt. Summary/footer rows
/// (totals, VAT, cash paid/change, bank/address lines) are deliberately skipped.
fn find_items(lines: &[&str], currency: &str) -> Vec<ReceiptItem> {
    let mut in_items = false;
    let mut items = Vec::new();
    for line in lines {
        let folded = collapse_spaces(&fold(line));
        if folded.is_empty() {
            continue;
        }
        if is_item_header(&folded) {
            in_items = true;
            continue;
        }
        if is_item_end(&folded) {
            in_items = false;
            continue;
        }
        if is_item_noise(&folded, line) {
            continue;
        }
        if let Some(item) = parse_item_line(line, currency, in_items) {
            items.push(item);
        }
    }
    items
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
        assert!(fields
            .items
            .iter()
            .all(|item| !item.raw.to_lowercase().contains("t6ng")
                && !item.raw.to_lowercase().contains("vat")));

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
}
