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
            if !(1..=31).contains(&day)
                || !(1..=12).contains(&month)
                || !(1990..=2100).contains(&year)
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

fn numbers_in(line: &str, currency: &str) -> Vec<i64> {
    let re = Regex::new(r"-?\d[\d.,]*\d|-?\d").expect("static number regex");
    re.find_iter(line)
        .filter_map(|m| parse_number_for(m.as_str(), currency))
        .collect()
}

fn total_range(currency: &str) -> std::ops::RangeInclusive<i64> {
    if currency == "VND" {
        1_000..=100_000_000_000
    } else {
        1..=10_000_000_000
    }
}

fn find_total(lines: &[&str], currency: &str) -> Option<i64> {
    let mut best: Option<(i32, i64)> = None;
    let range = total_range(currency);
    for (index, line) in lines.iter().enumerate() {
        let folded = fold(line);
        let Some(priority) = total_priority(&folded) else {
            continue;
        };
        let mut values = numbers_in(line, currency);
        if values.is_empty() {
            if let Some(next) = lines.get(index + 1) {
                values = numbers_in(next, currency);
            }
        }
        let Some(value) = values
            .into_iter()
            .filter(|v| range.contains(v))
            .max()
        else {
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
    best.map(|(_, value)| value)
}

/// Match total labels tolerating the character swaps Windows OCR makes when
/// Vietnamese diacritics are missing: `Tổng` often arrives as `T6nq`, `T0ng`
/// or `T ng`, and `toán` as `t0an`.
fn total_priority(folded: &str) -> Option<i32> {
    static PATTERNS: OnceLock<Vec<(Regex, i32)>> = OnceLock::new();
    static DENY: OnceLock<Vec<Regex>> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        [
            (r"T\s*[O0Q6E]?\s*N[GQ]\s*C[O0Q6E]N[GQ]", 100),
            (r"GRAND\s*TOTAL", 100),
            (r"T\s*[O0Q6E]?\s*N[GQ]\s*THANH\s*T[O0Q6E]AN", 96),
            (r"T\s*[O0Q6E]?\s*N[GQ]\s*TI[O0Q6EBN]N", 92),
            (r"TIEN\s*KHACH\s*,?\s*TRA", 88),
            (r"THANH\s*T[O0Q6E]AN", 84),
            (r"T\s*[O0Q6E]?\s*N[GQ]", 76),
            (r"TOTAL", 72),
            (r"THANH\s*TI[O0Q6E]N", 60),
        ]
        .iter()
        .map(|(pattern, priority)| (Regex::new(pattern).expect("static total regex"), *priority))
        .collect()
    });
    let deny = DENY.get_or_init(|| {
        [
            r"T\s*[O0Q6]?\s*N[GQ]\s*SL",
            r"T\s*[O0Q6]?\s*N[GQ]\s*S[O0Q6]\s*LU",
            r"T\s*[O0Q6]?\s*N[GQ]\s*M[O0Q6]N",
            r"T\s*[O0Q6]?\s*N[GQ]\s*C[O0Q6]N[GQ]\s*TY",
        ]
        .iter()
        .map(|pattern| Regex::new(pattern).expect("static deny regex"))
        .collect()
    });
    if deny.iter().any(|regex| regex.is_match(folded)) || folded.contains("PHIEU THANH TOAN") {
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
        let values = numbers_in(line, currency);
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
            if let Some(value) = numbers_in(next, currency)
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
    for line in lines.iter().take(16) {
        let folded = fold(line);
        for cap in re.captures_iter(&folded) {
            let token = cap[1].trim_matches(|ch: char| ch == '.' || ch == '/' || ch == '-');
            if token.chars().filter(char::is_ascii_digit).count() >= 4
                && !Regex::new(r"^\d{1,2}[/.-]\d{1,2}[/.-]\d{2,4}$")
                    .unwrap()
                    .is_match(token)
            {
                return Some(token.to_string());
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
}
