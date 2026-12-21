//! Heuristic parser for **pasted** bank/wallet notifications.
//!
//! Vietnamese banks do not offer a personal API and we deliberately do not log
//! in or scrape (decision D21). The realistic manual path is: the user copies an
//! SMS / app notification / clipboard line and pastes it into the app. This
//! module turns that text into *suggested* fields for the Add form. It never
//! saves anything and it is intentionally conservative: when it is not sure it
//! returns a warning instead of inventing data.
//!
//! The parser is format-agnostic on purpose (no per-bank template needed):
//! it looks for a signed/grouped amount, a dd/mm/yyyy date, a `TK ...1234`
//! account hint, the content after `ND:`/`Nội dung:` and the `Số dư:` balance.

use std::sync::OnceLock;

use regex::Regex;
use serde::Serialize;
use xu_domain::money::Currency;

use crate::amount::parse_amount_minor;
use crate::error::{IngestError, Result};
use crate::template::Direction;

/// Below this a "number" is a card suffix, a day or a time, not money.
const MIN_AMOUNT_MINOR: i64 = 1_000;
/// Above this a number is a reference code or a typo.
const MAX_AMOUNT_MINOR: i64 = 100_000_000_000;
const NOTE_MAX_CHARS: usize = 160;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ParsedNotification {
    /// Signed minor units: expense < 0, income > 0.
    pub amount_minor: i64,
    /// `yyyy-mm-dd` when a date was found.
    pub occurred_date: Option<String>,
    /// Last 4 digits of the account/card mentioned in the message.
    pub last4: Option<String>,
    pub note: String,
    pub balance_after_minor: Option<i64>,
    pub direction: Direction,
    /// Full original pasted message (never truncated) so the saved
    /// transaction keeps the whole content, not only the parsed total.
    pub raw_text: String,
    /// Everything the user should double-check before saving.
    pub warnings: Vec<String>,
}

/// Parse a pasted SMS / app notification. Returns an error only when no
/// plausible transaction amount exists.
pub fn parse_notification(text: &str) -> Result<ParsedNotification> {
    let text = text.trim();
    if text.is_empty() {
        return Err(IngestError::Other(
            "chưa có nội dung tin nhắn để phân tích".to_string(),
        ));
    }
    if let Some(code) = foreign_currency_marker(text) {
        return Err(IngestError::Other(format!(
            "tin nhắn có vẻ dùng ngoại tệ ({code}) — không tự động quy đổi sang VND và không lưu bừa; hãy nhập giao dịch ở mục Thêm với tỷ giá"
        )));
    }
    let folded = fold_ascii(text);
    let currency = Currency::vnd();
    let mut warnings = vec![
        "Kết quả chỉ là gợi ý từ tin nhắn — kiểm tra lại số tiền, ngày và tài khoản trước khi lưu."
            .to_string(),
    ];

    let date_spans = date_spans(text);
    let occurred_date = date_spans.first().and_then(|span| span.value.clone());

    let balance = find_balance(text, &currency);
    let balance_span = balance.as_ref().map(|b| b.span.clone());

    let last4 = find_last4(text);

    let mut candidates: Vec<Candidate> = Vec::new();
    for m in token_re().find_iter(text) {
        let span = m.start()..m.end();
        if overlaps_any(
            &span,
            &date_spans
                .iter()
                .map(|d| d.span.clone())
                .collect::<Vec<_>>(),
        ) {
            continue;
        }
        if let Some(balance_span) = &balance_span {
            if overlaps_any(&span, &[balance_span.clone()]) {
                continue;
            }
        }
        if let Some(last4) = &last4 {
            if overlaps_any(&span, &[last4.span.clone()]) {
                continue;
            }
        }
        let Some(value) = parse_amount_minor(m.as_str(), &currency) else {
            continue;
        };
        let magnitude = value.abs();
        if !(MIN_AMOUNT_MINOR..=MAX_AMOUNT_MINOR).contains(&magnitude) {
            continue;
        }
        let before = window_before(text, m.start(), 40);
        let before_folded = fold_ascii(&before);
        let after = window_after(text, m.end(), 8);
        let has_currency = after.trim_start().starts_with('đ')
            || after.trim_start().starts_with('₫')
            || after.trim_start().to_ascii_lowercase().starts_with("vnd")
            || before_folded.trim_end().ends_with("vnd")
            || before_folded.trim_end().ends_with('đ');
        let has_sign = m.as_str().trim_start().starts_with('-')
            || m.as_str().trim_start().starts_with('+')
            || before_folded.trim_end().ends_with('-')
            || before_folded.trim_end().ends_with('+');
        let grouped = m.as_str().contains('.') || m.as_str().contains(',');
        let digits = m.as_str().chars().filter(|c| c.is_ascii_digit()).count();
        let near_keyword = AMOUNT_HINTS.iter().any(|hint| before_folded.contains(hint));
        // A bare 4-digit number is ambiguous (year, time, card suffix).
        let strong = has_currency || has_sign || grouped || digits >= 5 || near_keyword;
        if !strong {
            continue;
        }
        let direction = direction_for(&before_folded, &folded, m.as_str());
        let hinted = has_sign || has_direction_hint(&before_folded, &folded);
        candidates.push(Candidate {
            value,
            direction,
            hinted,
        });
    }

    if candidates.is_empty() {
        let reason = if balance.is_some() {
            "chỉ thấy số dư, không thấy số tiền giao dịch"
        } else {
            "không thấy số tiền giao dịch trong tin nhắn"
        };
        return Err(IngestError::Other(reason.to_string()));
    }

    if candidates.len() > 1 {
        warnings.push(
            "Thấy nhiều số tiền — đã chọn số tiền giao dịch đầu tiên; kiểm tra lại.".to_string(),
        );
    }
    let chosen = candidates.remove(0);
    let direction = chosen.direction;
    let amount_minor = if direction == Direction::Out {
        -chosen.value.abs()
    } else {
        chosen.value.abs()
    };

    if occurred_date.is_none() {
        warnings.push("Không thấy ngày giao dịch — dùng ngày hôm nay.".to_string());
    }
    if !chosen.hinted && direction == Direction::Out {
        warnings.push("Không thấy dấu hiệu thu/chi — tạm tính là chi.".to_string());
    }
    if let Some(last4) = &last4 {
        warnings.push(format!(
            "Tin nhắn nhắc tài khoản/thẻ …{} — chọn đúng tài khoản.",
            last4.value
        ));
    }

    let note = find_note(text).unwrap_or_default();
    if note.is_empty() {
        warnings.push("Không thấy nội dung giao dịch — nhập tay nếu cần.".to_string());
    }

    Ok(ParsedNotification {
        amount_minor,
        occurred_date,
        last4: last4.map(|l| l.value),
        note,
        balance_after_minor: balance.map(|b| b.value),
        direction,
        raw_text: text.to_string(),
        warnings,
    })
}

/// One message from a pasted block of notifications (M1 batch paste).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NotificationBatchItem {
    /// 1-based line number in the pasted text where this message starts.
    pub line: usize,
    /// Flattened original text for the preview table.
    pub raw: String,
    /// Present when the message yielded a suggestion.
    pub parsed: Option<ParsedNotification>,
    /// Present when the message was rejected.
    pub error: Option<String>,
}

/// Split pasted text into individual messages and parse each one.
///
/// Messages are separated by blank lines. Inside one paragraph, if **every**
/// non-empty line parses on its own (a list of one-line SMS/app notifications),
/// each line becomes a separate item; otherwise the paragraph is parsed as one
/// multi-line notification. Rejected items stay in the result so the preview
/// can show what was not understood.
pub fn parse_notifications(text: &str) -> Vec<NotificationBatchItem> {
    let lines: Vec<&str> = text.lines().collect();
    let mut messages: Vec<(usize, String)> = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        while index < lines.len() && lines[index].trim().is_empty() {
            index += 1;
        }
        if index >= lines.len() {
            break;
        }
        let start = index;
        let mut block = Vec::new();
        while index < lines.len() && !lines[index].trim().is_empty() {
            block.push(lines[index].trim());
            index += 1;
        }
        let split_lines =
            block.len() > 1 && block.iter().all(|line| parse_notification(line).is_ok());
        if split_lines {
            for (offset, line) in block.iter().enumerate() {
                messages.push((start + offset + 1, (*line).to_string()));
            }
        } else {
            messages.push((start + 1, block.join("\n")));
        }
    }

    messages
        .into_iter()
        .map(|(line, raw)| match parse_notification(&raw) {
            Ok(parsed) => NotificationBatchItem {
                line,
                raw: preview_raw(&raw),
                parsed: Some(parsed),
                error: None,
            },
            Err(err) => NotificationBatchItem {
                line,
                raw: preview_raw(&raw),
                parsed: None,
                error: Some(err.to_string()),
            },
        })
        .collect()
}

/// Pasted notifications are parsed as VND whole đồng. Detect obvious foreign
/// currency markers so a USD/CNY amount is never silently stored as VND.
fn foreign_currency_marker(text: &str) -> Option<&'static str> {
    let upper = text.to_uppercase();
    let cny = upper.contains("CNY")
        || upper.contains("RMB")
        || upper.contains('¥')
        || upper.contains('￥')
        || upper.contains('元')
        || upper.contains("人民币");
    if cny {
        return Some("CNY");
    }
    let usd = upper.contains("USD") || upper.contains("US$") || upper.contains('$');
    if usd {
        return Some("USD");
    }
    None
}

fn preview_raw(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > 160 {
        format!("{}…", flat.chars().take(160).collect::<String>())
    } else {
        flat
    }
}

struct Candidate {
    value: i64,
    direction: Direction,
    hinted: bool,
}

struct SpanValue<T> {
    span: std::ops::Range<usize>,
    value: T,
}

struct DateSpan {
    span: std::ops::Range<usize>,
    value: Option<String>,
}

fn token_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"([+-])?\s?(\d{1,3}(?:[.,]\d{3})+|\d+)").expect("token regex"))
}

fn date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(\d{1,2})[/-](\d{1,2})[/-](\d{2,4})\b").expect("date regex")
    })
}

fn iso_date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(\d{4})-(\d{2})-(\d{2})\b").expect("iso date regex"))
}

fn balance_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)(?:số dư(?: khả dụng)?|so du(?: kha dung)?|sd)\s*[:\-]?\s*([+-]?\s?\d{1,3}(?:[.,]\d{3})+|\d+)",
        )
        .expect("balance regex")
    })
}

fn last4_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:tài khoản|tai khoan|tk|thẻ|the|card)\s*[:\-]?\s*(?:\*+\s*)?(\d{2,8})\b")
            .expect("last4 regex")
    })
}

fn masked_last4_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\*{2,}\s?(\d{4})\b").expect("masked last4 regex"))
}

fn note_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)(?:nội dung(?: gd)?|noi dung(?: gd)?|diễn giải|dien giai|mô tả|mo ta|description|remark|\bnd)\s*[:\-]\s*([^\r\n|;]+)",
        )
        .expect("note regex")
    })
}

fn merchant_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\btại\s+([^\r\n|;]+)").expect("merchant regex"))
}

const AMOUNT_HINTS: &[&str] = &[
    "so tien",
    "ps",
    "gd",
    "giao dich",
    "phat sinh",
    "ghi no",
    "ghi co",
    "tru",
    "cong",
    "thanh toan",
    "nhan",
    "chuyen",
];

const OUT_HINTS: &[&str] = &[
    "ghi no",
    "tru",
    "rut",
    "thanh toan",
    "mua",
    "chuyen di",
    "chuyen tien",
    "phi",
    "chi",
];

const IN_HINTS: &[&str] = &[
    "ghi co",
    "cong",
    "nhan",
    "hoan",
    "chuyen den",
    "chuyen vao",
    "thu",
];

fn direction_for(before_folded: &str, all_folded: &str, token: &str) -> Direction {
    let trimmed = token.trim_start();
    if trimmed.starts_with('-') {
        return Direction::Out;
    }
    if trimmed.starts_with('+') {
        return Direction::In;
    }
    if OUT_HINTS.iter().any(|hint| before_folded.contains(hint)) {
        return Direction::Out;
    }
    if IN_HINTS.iter().any(|hint| before_folded.contains(hint)) {
        return Direction::In;
    }
    if all_folded.contains("ghi no") {
        return Direction::Out;
    }
    if all_folded.contains("ghi co") {
        return Direction::In;
    }
    Direction::Out
}

fn has_direction_hint(before_folded: &str, all_folded: &str) -> bool {
    OUT_HINTS.iter().any(|hint| before_folded.contains(hint))
        || IN_HINTS.iter().any(|hint| before_folded.contains(hint))
        || all_folded.contains("ghi no")
        || all_folded.contains("ghi co")
}

fn find_balance(text: &str, currency: &Currency) -> Option<SpanValue<i64>> {
    let captures = balance_re().captures(text)?;
    let number = captures.get(1)?;
    let value = parse_amount_minor(number.as_str(), currency)?;
    Some(SpanValue {
        span: number.start()..number.end(),
        value,
    })
}

fn find_last4(text: &str) -> Option<SpanValue<String>> {
    for regex in [last4_re(), masked_last4_re()] {
        if let Some(captures) = regex.captures(text) {
            let digits = captures.get(1)?;
            let raw = digits.as_str();
            if raw.len() < 4 {
                continue;
            }
            let last4 = raw[raw.len() - 4..].to_string();
            return Some(SpanValue {
                span: digits.start()..digits.end(),
                value: last4,
            });
        }
    }
    None
}

fn date_spans(text: &str) -> Vec<DateSpan> {
    let mut spans = Vec::new();
    for captures in date_re().captures_iter(text) {
        let Some(whole) = captures.get(0) else {
            continue;
        };
        let day = captures.get(1).and_then(|m| m.as_str().parse::<u32>().ok());
        let month = captures.get(2).and_then(|m| m.as_str().parse::<u32>().ok());
        let year = captures
            .get(3)
            .and_then(|m| m.as_str().parse::<u32>().ok())
            .map(|year| if year < 100 { 2000 + year } else { year });
        let value = match (day, month, year) {
            (Some(day), Some(month), Some(year))
                if (1..=31).contains(&day)
                    && (1..=12).contains(&month)
                    && (2000..=2100).contains(&year) =>
            {
                Some(format!("{year:04}-{month:02}-{day:02}"))
            }
            _ => None,
        };
        spans.push(DateSpan {
            span: whole.start()..whole.end(),
            value,
        });
    }
    if spans.is_empty() {
        if let Some(captures) = iso_date_re().captures(text) {
            if let Some(whole) = captures.get(0) {
                spans.push(DateSpan {
                    span: whole.start()..whole.end(),
                    value: Some(whole.as_str().to_string()),
                });
            }
        }
    }
    spans
}

fn find_note(text: &str) -> Option<String> {
    let raw = note_re()
        .captures(text)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str())
        .or_else(|| {
            merchant_re()
                .captures(text)
                .and_then(|c| c.get(1))
                .map(|m| m.as_str())
        })?;
    let mut note = raw.trim().to_string();
    // Cut the trailing balance/date that often follows the content on one line.
    let lower = fold_ascii(&note);
    for marker in [" so du", " sd ", " luc ", " vao luc ", " thoi gian"] {
        if let Some(pos) = lower.find(marker) {
            note.truncate(pos);
            break;
        }
    }
    let note = note.trim().trim_matches(['.', ',', ';', '|', '-']).trim();
    if note.is_empty() {
        return None;
    }
    let mut note = note.to_string();
    if note.chars().count() > NOTE_MAX_CHARS {
        note = note.chars().take(NOTE_MAX_CHARS).collect::<String>() + "…";
    }
    Some(note)
}

fn overlaps_any(span: &std::ops::Range<usize>, spans: &[std::ops::Range<usize>]) -> bool {
    spans
        .iter()
        .any(|other| span.start < other.end && other.start < span.end)
}

fn window_before(text: &str, start: usize, max_chars: usize) -> String {
    let mut begin = start;
    for (count, (index, _)) in text[..start].char_indices().rev().enumerate() {
        if count >= max_chars {
            break;
        }
        begin = index;
    }
    text[begin..start].to_string()
}

fn window_after(text: &str, end: usize, max_chars: usize) -> String {
    let mut finish = end;
    for (count, (index, ch)) in text[end..].char_indices().enumerate() {
        if count >= max_chars {
            break;
        }
        finish = end + index + ch.len_utf8();
    }
    text[end..finish].to_string()
}

/// Fold Vietnamese diacritics to ASCII so keyword matching survives both
/// `Số dư` and `So du` (and uppercase/lowercase).
fn fold_ascii(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let folded = match ch {
            'à' | 'á' | 'ạ' | 'ả' | 'ã' | 'â' | 'ầ' | 'ấ' | 'ậ' | 'ẩ' | 'ẫ' | 'ă' | 'ằ' | 'ắ'
            | 'ặ' | 'ẳ' | 'ẵ' => 'a',
            'è' | 'é' | 'ẹ' | 'ẻ' | 'ẽ' | 'ê' | 'ề' | 'ế' | 'ệ' | 'ể' | 'ễ' => {
                'e'
            }
            'ì' | 'í' | 'ị' | 'ỉ' | 'ĩ' => 'i',
            'ò' | 'ó' | 'ọ' | 'ỏ' | 'õ' | 'ô' | 'ồ' | 'ố' | 'ộ' | 'ổ' | 'ỗ' | 'ơ' | 'ờ' | 'ớ'
            | 'ợ' | 'ở' | 'ỡ' => 'o',
            'ù' | 'ú' | 'ụ' | 'ủ' | 'ũ' | 'ư' | 'ừ' | 'ứ' | 'ự' | 'ử' | 'ữ' => {
                'u'
            }
            'ỳ' | 'ý' | 'ỵ' | 'ỷ' | 'ỹ' => 'y',
            'đ' => 'd',
            'À' | 'Á' | 'Ạ' | 'Ả' | 'Ã' | 'Â' | 'Ầ' | 'Ấ' | 'Ậ' | 'Ẩ' | 'Ẫ' | 'Ă' | 'Ằ' | 'Ắ'
            | 'Ặ' | 'Ẳ' | 'Ẵ' => 'A',
            'È' | 'É' | 'Ẹ' | 'Ẻ' | 'Ẽ' | 'Ê' | 'Ề' | 'Ế' | 'Ệ' | 'Ể' | 'Ễ' => {
                'E'
            }
            'Ì' | 'Í' | 'Ị' | 'Ỉ' | 'Ĩ' => 'I',
            'Ò' | 'Ó' | 'Ọ' | 'Ỏ' | 'Õ' | 'Ô' | 'Ồ' | 'Ố' | 'Ộ' | 'Ổ' | 'Ỗ' | 'Ơ' | 'Ờ' | 'Ớ'
            | 'Ợ' | 'Ở' | 'Ỡ' => 'O',
            'Ù' | 'Ú' | 'Ụ' | 'Ủ' | 'Ũ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ự' | 'Ử' | 'Ữ' => {
                'U'
            }
            'Ỳ' | 'Ý' | 'Ỵ' | 'Ỷ' | 'Ỹ' => 'Y',
            'Đ' => 'D',
            other => other,
        };
        out.push(folded.to_ascii_lowercase());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mb_debit_with_balance() {
        let parsed = parse_notification(
            "MB Bank: TK 1234 vừa ghi nợ -45.000VND lúc 12/12/2026 08:30. \
             ND: GRAB* RIDE. Số dư: 1.234.567VND",
        )
        .expect("parse");
        assert_eq!(parsed.amount_minor, -45_000);
        assert_eq!(parsed.direction, Direction::Out);
        assert_eq!(parsed.occurred_date.as_deref(), Some("2026-12-12"));
        assert_eq!(parsed.last4.as_deref(), Some("1234"));
        assert_eq!(parsed.note, "GRAB* RIDE");
        assert_eq!(parsed.balance_after_minor, Some(1_234_567));
    }

    #[test]
    fn income_without_diacritics() {
        let parsed = parse_notification(
            "Techcombank: TK *5678 + 2.500.000 VND. ND: NHAN LUONG. So du: 5.000.000 VND",
        )
        .expect("parse");
        assert_eq!(parsed.amount_minor, 2_500_000);
        assert_eq!(parsed.direction, Direction::In);
        assert_eq!(parsed.last4.as_deref(), Some("5678"));
        assert_eq!(parsed.note, "NHAN LUONG");
        assert_eq!(parsed.balance_after_minor, Some(5_000_000));
        assert!(
            !parsed
                .warnings
                .iter()
                .any(|w| w.contains("dấu hiệu thu/chi"))
        );
    }

    #[test]
    fn app_notification_multiline() {
        let parsed = parse_notification(
            "Bạn vừa thanh toán 89.000đ tại SHOPEE\n\
             Số dư khả dụng: 2.111.000đ\n\
             12/12/2026 09:15",
        )
        .expect("parse");
        assert_eq!(parsed.amount_minor, -89_000);
        assert_eq!(parsed.occurred_date.as_deref(), Some("2026-12-12"));
        assert_eq!(parsed.note, "SHOPEE");
        assert_eq!(parsed.balance_after_minor, Some(2_111_000));
    }

    #[test]
    fn plain_digits_amount() {
        let parsed = parse_notification("GD: -45000 VND. ND: CA PHE").expect("parse");
        assert_eq!(parsed.amount_minor, -45_000);
        assert_eq!(parsed.note, "CA PHE");
    }

    #[test]
    fn balance_only_is_rejected() {
        let error = parse_notification("Số dư khả dụng: 1.234.567 VND").unwrap_err();
        assert!(error.to_string().contains("số dư"));
    }

    #[test]
    fn no_amount_is_rejected() {
        let error = parse_notification("Ngân hàng thông báo bảo trì hệ thống.").unwrap_err();
        assert!(error.to_string().contains("số tiền"));
    }

    #[test]
    fn date_only_message_keeps_other_fields() {
        let parsed = parse_notification("TK 9999 - 12.000đ NT: Anh Tuan").expect("parse");
        assert_eq!(parsed.amount_minor, -12_000);
        assert_eq!(parsed.last4.as_deref(), Some("9999"));
        assert!(parsed.occurred_date.is_none());
        assert!(parsed.warnings.iter().any(|w| w.contains("ngày")));
    }

    #[test]
    fn batch_splits_blank_line_separated_messages() {
        let text = "MB Bank: TK 1234 vừa ghi nợ -45.000VND lúc 12/12/2026 08:30. ND: GRAB* RIDE. Số dư: 1.234.567VND\n\n\
                    Techcombank: TK *5678 + 2.500.000 VND. ND: NHAN LUONG. So du: 5.000.000 VND\n";
        let items = parse_notifications(text);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].line, 1);
        assert_eq!(items[0].parsed.as_ref().unwrap().amount_minor, -45_000);
        assert_eq!(items[1].line, 3);
        assert_eq!(items[1].parsed.as_ref().unwrap().amount_minor, 2_500_000);
        assert!(items.iter().all(|item| item.error.is_none()));
    }

    #[test]
    fn batch_splits_one_line_messages_without_blank_lines() {
        let text = "TK 1234 -45.000VND 12/12/2026 ND: GRAB\n\
                    TK 1234 -89.000VND 13/12/2026 ND: SHOPEE\n\
                    TK 1234 +100.000VND 14/12/2026 ND: HOAN TIEN";
        let items = parse_notifications(text);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].line, 1);
        assert_eq!(items[0].parsed.as_ref().unwrap().note, "GRAB");
        assert_eq!(items[1].line, 2);
        assert_eq!(items[1].parsed.as_ref().unwrap().amount_minor, -89_000);
        assert_eq!(items[2].line, 3);
        assert_eq!(items[2].parsed.as_ref().unwrap().amount_minor, 100_000);
    }

    #[test]
    fn batch_keeps_multiline_notification_together() {
        let text = "Bạn vừa thanh toán 89.000đ tại SHOPEE\n\
                    Số dư khả dụng: 2.111.000đ\n\
                    12/12/2026 09:15";
        let items = parse_notifications(text);
        assert_eq!(items.len(), 1);
        let parsed = items[0].parsed.as_ref().unwrap();
        assert_eq!(parsed.amount_minor, -89_000);
        assert_eq!(parsed.note, "SHOPEE");
        assert_eq!(parsed.balance_after_minor, Some(2_111_000));
        assert_eq!(parsed.occurred_date.as_deref(), Some("2026-12-12"));
    }

    #[test]
    fn batch_reports_rejected_items_and_empty_input() {
        let items = parse_notifications(
            "TK 1234 -45.000VND 12/12/2026 ND: GRAB\n\nNgân hàng thông báo bảo trì hệ thống.",
        );
        assert_eq!(items.len(), 2);
        assert!(items[0].parsed.is_some());
        assert!(items[1].parsed.is_none());
        assert!(items[1].error.as_deref().unwrap().contains("số tiền"));
        assert_eq!(items[1].line, 3);
        assert!(parse_notifications("   \n\n").is_empty());
        assert_eq!(parse_notifications("  \r\n  ").len(), 0);
    }

    #[test]
    fn foreign_currency_notifications_are_rejected_not_parsed_as_vnd() {
        for text in [
            "Visa: TK 1234 -10.00 USD 12/12/2026 ND: AWS",
            "Visa: -$10.50 12/12/2026 ND: NETFLIX",
            "Visa: -CNY 88.50 12/12/2026 ND: ALIPAY",
            "Visa: -¥88.50 12/12/2026 ND: TAOBAO",
        ] {
            let err = parse_notification(text).unwrap_err().to_string();
            assert!(err.contains("ngoại tệ"), "unexpected error: {err}");
        }
        let items = parse_notifications("TK 1234 -10.00 USD ND: AWS");
        assert_eq!(items.len(), 1);
        assert!(items[0].parsed.is_none());
        assert!(items[0].error.as_deref().unwrap().contains("ngoại tệ"));
    }

    #[test]
    fn batch_joined_single_message_with_hint_line() {
        // A single SMS whose second line is just a date must not split into a
        // parsed item plus a rejected item.
        let items = parse_notifications("TK 1234 -45.000VND ND: GRAB\n12/12/2026");
        assert_eq!(items.len(), 1);
        let parsed = items[0].parsed.as_ref().unwrap();
        assert_eq!(parsed.amount_minor, -45_000);
        assert_eq!(parsed.occurred_date.as_deref(), Some("2026-12-12"));
    }

    #[test]
    fn parsed_notification_keeps_full_raw_text() {
        let message = format!(
            "TK 1234 -45.000VND 12/12/2026 ND: {}",
            "NOI DUNG RAT DAI ".repeat(20)
        );
        let parsed = parse_notification(&message).expect("parse");
        assert_eq!(parsed.raw_text, message.trim());
        assert!(parsed.raw_text.chars().count() > 160);

        let items = parse_notifications(&message);
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0].parsed.as_ref().unwrap().raw_text,
            message.trim(),
            "batch parsed item must keep the whole message"
        );
        // The table preview stays bounded; only the saved details are full.
        assert!(items[0].raw.chars().count() <= 161);
    }
}
