//! Parsing helpers for amounts as they appear in Vietnamese SMS/email/statements.

use xu_domain::money::Currency;

/// Parse a human amount like `1.234.567`, `1.234.567,89`, `-45.000`, `(45.000)`
/// into signed minor units for `currency`.
pub fn parse_amount_minor(raw: &str, currency: &Currency) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Reject prose: only currency codes/symbols may sit next to the number.
    let upper = trimmed.to_uppercase();
    let without_codes = upper
        .replace("VND", " ")
        .replace("VNĐ", " ")
        .replace("USD", " ")
        .replace("US$", " ")
        .replace("CNY", " ")
        .replace("RMB", " ")
        .replace("CN¥", " ")
        .replace("人民币", " ")
        .replace('元', " ")
        .replace("EUR", " ")
        .replace("JPY", " ")
        .replace("GBP", " ")
        .replace('Đ', " ")
        .replace('₫', " ")
        .replace('¥', " ")
        .replace('￥', " ");
    if without_codes.chars().any(|c| c.is_alphabetic()) {
        return None;
    }

    let negative = trimmed.starts_with('-')
        || trimmed.starts_with('−')
        || trimmed.ends_with('-')
        || (trimmed.starts_with('(') && trimmed.ends_with(')'));

    let cleaned: String = trimmed
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect();
    if cleaned.is_empty() {
        return None;
    }

    let minor_unit = currency.minor_unit();
    let (int_part, frac_part) = split_decimal(&cleaned, minor_unit)?;
    let int_digits: String = int_part.chars().filter(|c| c.is_ascii_digit()).collect();
    if int_digits.is_empty() {
        return None;
    }
    let major: i128 = int_digits.parse().ok()?;
    let factor = 10_i128.pow(minor_unit);
    let mut minor = major.checked_mul(factor)?;

    if minor_unit > 0 {
        let mut frac: String = frac_part.chars().filter(|c| c.is_ascii_digit()).collect();
        frac.truncate(minor_unit as usize);
        while frac.len() < minor_unit as usize {
            frac.push('0');
        }
        if !frac.is_empty() {
            minor = minor.checked_add(frac.parse::<i128>().ok()?)?;
        }
    }

    let minor = if negative { -minor } else { minor };
    i64::try_from(minor).ok()
}

/// Returns `(integer_part, fractional_part)` with thousands separators still in
/// the integer part; callers strip them.
fn split_decimal(cleaned: &str, minor_unit: u32) -> Option<(&str, &str)> {
    if minor_unit == 0 {
        return Some((cleaned, ""));
    }

    let last_dot = cleaned.rfind('.');
    let last_comma = cleaned.rfind(',');
    let decimal_pos = match (last_dot, last_comma) {
        (Some(d), Some(c)) => Some(d.max(c)),
        (Some(p), None) | (None, Some(p)) => {
            let digits_after = cleaned[p + 1..]
                .chars()
                .filter(|c| c.is_ascii_digit())
                .count();
            // Exactly three digits after the only separator looks like a
            // thousands group (`1.234` / `45,000`), otherwise a decimal part.
            if digits_after == 0 || digits_after == 3 {
                None
            } else {
                Some(p)
            }
        }
        (None, None) => None,
    };

    match decimal_pos {
        Some(pos) => Some((&cleaned[..pos], &cleaned[pos + 1..])),
        None => Some((cleaned, "")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vnd_amounts() {
        let vnd = Currency::vnd();
        assert_eq!(parse_amount_minor("1.234.567", &vnd), Some(1_234_567));
        assert_eq!(parse_amount_minor("45.000", &vnd), Some(45_000));
        assert_eq!(parse_amount_minor("-45.000", &vnd), Some(-45_000));
        assert_eq!(parse_amount_minor("−45.000", &vnd), Some(-45_000));
        assert_eq!(parse_amount_minor("45.000-", &vnd), Some(-45_000));
        assert_eq!(parse_amount_minor("+50.000 VND", &vnd), Some(50_000));
        assert_eq!(parse_amount_minor("(45.000)", &vnd), Some(-45_000));
        assert_eq!(parse_amount_minor("So tien 1.500.000 d", &vnd), None);
    }

    #[test]
    fn usd_amounts() {
        let usd = Currency::new("USD").unwrap();
        assert_eq!(parse_amount_minor("12.50", &usd), Some(1_250));
        assert_eq!(parse_amount_minor("1,234.56", &usd), Some(123_456));
        assert_eq!(parse_amount_minor("1.234,56", &usd), Some(123_456));
        assert_eq!(parse_amount_minor("12", &usd), Some(1_200));
        assert_eq!(parse_amount_minor("45,000", &usd), Some(4_500_000));
        assert_eq!(parse_amount_minor("10.5", &usd), Some(1_050));
        assert_eq!(parse_amount_minor("$10.50", &usd), Some(1_050));
        let cny = Currency::new("CNY").unwrap();
        assert_eq!(parse_amount_minor("¥88.50", &cny), Some(8_850));
        assert_eq!(parse_amount_minor("CNY 100", &cny), Some(10_000));
    }
}
