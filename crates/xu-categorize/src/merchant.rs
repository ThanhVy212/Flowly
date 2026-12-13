//! Merchant name normalization (plan-v3 §4.2 step 3).

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Remove Vietnamese diacritics and lowercase/uppercase consistently.
pub fn strip_diacritics(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            'đ' => 'd',
            'Đ' => 'D',
            _ => c,
        })
        .collect::<String>()
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect()
}

/// Tokens that carry no merchant identity in bank descriptions.
const NOISE_TOKENS: &[&str] = &[
    "THANH",
    "TOAN",
    "TT",
    "QR",
    "POS",
    "THE",
    "GD",
    "GIAO",
    "DICH",
    "NAP",
    "RUT",
    "CHUYEN",
    "KHOAN",
    "CK",
    "HOAN",
    "TIEN",
    "THU",
    "CHI",
    "TK",
    "TAI",
    "KHOAN",
    "MBBANK",
    "MB",
    "ACB",
    "TCB",
    "TECHCOMBANK",
    "VIETQR",
    "VNPAY",
    "MOMO",
];

/// Clean a raw bank description into a stable merchant key:
/// `THANH TOAN QR GRAB*` -> `GRAB`.
pub fn normalize_merchant(input: &str) -> String {
    let upper = strip_diacritics(input).to_uppercase();
    let mut tokens: Vec<&str> = upper
        .split(|c: char| !c.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .collect();

    while let Some(first) = tokens.first() {
        if NOISE_TOKENS.contains(first) {
            tokens.remove(0);
        } else {
            break;
        }
    }

    let kept: Vec<&str> = tokens
        .into_iter()
        .filter(|token| {
            let digits = token.chars().filter(|c| c.is_ascii_digit()).count();
            let letters = token.chars().filter(|c| c.is_alphabetic()).count();
            if letters == 0 {
                return false; // bare numbers / card fragments
            }
            // Reference-like codes: letters + many digits (FT123456, REF998877).
            if digits >= 4 && letters <= 4 {
                return false;
            }
            true
        })
        .collect();

    kept.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_vietnamese_diacritics() {
        assert_eq!(strip_diacritics("Cà phê Đà Nẵng"), "Ca phe Da Nang");
        assert_eq!(strip_diacritics("Lì xì"), "Li xi");
    }

    #[test]
    fn normalizes_bank_noise() {
        assert_eq!(normalize_merchant("THANH TOAN QR GRAB*"), "GRAB");
        assert_eq!(
            normalize_merchant("THANH TOAN THE POS SHOPEE 123456"),
            "SHOPEE"
        );
        assert_eq!(normalize_merchant("GD THE VINCOM+"), "VINCOM");
        assert_eq!(normalize_merchant("Chuyen khoan tien nha"), "NHA");
        assert_eq!(normalize_merchant("Cà phê Highland"), "CA PHE HIGHLAND");
    }
}
