use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// ISO-4217-like currency code, stored uppercase.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Currency(String);

impl Currency {
    pub const VND: &'static str = "VND";
    pub const USD: &'static str = "USD";
    pub const CNY: &'static str = "CNY";

    pub fn new(code: impl AsRef<str>) -> Result<Self> {
        let code = code.as_ref().trim().to_ascii_uppercase();
        if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err(Error::InvalidCurrency(code));
        }
        Ok(Self(code))
    }

    pub fn vnd() -> Self {
        Self(Self::VND.to_string())
    }

    pub fn code(&self) -> &str {
        &self.0
    }

    /// Number of decimal digits used by the currency.
    pub fn minor_unit(&self) -> u32 {
        match self.0.as_str() {
            "VND" | "JPY" | "KRW" | "CLP" | "ISK" => 0,
            "BHD" | "KWD" | "OMR" | "TND" => 3,
            _ => 2,
        }
    }

    pub fn symbol(&self) -> &'static str {
        match self.0.as_str() {
            "VND" => "₫",
            "USD" => "$",
            "EUR" => "€",
            "CNY" => "¥",
            "JPY" => "¥",
            _ => "",
        }
    }

    pub fn parse_units(&self, major: i64) -> Result<i64> {
        let factor = 10_i64.pow(self.minor_unit());
        major.checked_mul(factor).ok_or(Error::AmountOverflow)
    }

    pub fn units_factor(&self) -> i64 {
        10_i64.pow(self.minor_unit())
    }
}

impl std::fmt::Display for Currency {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::str::FromStr for Currency {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        Self::new(s)
    }
}

/// An exact amount of money: signed integer in the currency's minor unit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Money {
    pub amount_minor: i64,
    #[serde(flatten)]
    pub currency: Currency,
}

impl Money {
    pub fn new(amount_minor: i64, currency: Currency) -> Self {
        Self {
            amount_minor,
            currency,
        }
    }

    pub fn vnd(amount_minor: i64) -> Self {
        Self::new(amount_minor, Currency::vnd())
    }

    pub fn is_zero(&self) -> bool {
        self.amount_minor == 0
    }

    pub fn is_negative(&self) -> bool {
        self.amount_minor < 0
    }

    pub fn is_positive(&self) -> bool {
        self.amount_minor > 0
    }

    pub fn abs(&self) -> Self {
        Self::new(self.amount_minor.abs(), self.currency.clone())
    }

    pub fn negated(&self) -> Self {
        Self::new(-self.amount_minor, self.currency.clone())
    }

    pub fn checked_add(&self, other: &Money) -> Result<Money> {
        self.ensure_same_currency(other)?;
        let amount_minor = self
            .amount_minor
            .checked_add(other.amount_minor)
            .ok_or(Error::AmountOverflow)?;
        Ok(Self::new(amount_minor, self.currency.clone()))
    }

    pub fn checked_sub(&self, other: &Money) -> Result<Money> {
        self.ensure_same_currency(other)?;
        let amount_minor = self
            .amount_minor
            .checked_sub(other.amount_minor)
            .ok_or(Error::AmountOverflow)?;
        Ok(Self::new(amount_minor, self.currency.clone()))
    }

    fn ensure_same_currency(&self, other: &Money) -> Result<()> {
        if self.currency != other.currency {
            return Err(Error::CurrencyMismatch(
                self.currency.code().to_string(),
                other.currency.code().to_string(),
            ));
        }
        Ok(())
    }

    /// Format for display, e.g. `1.234.567 ₫` or `-12,50 $`.
    pub fn display(&self) -> String {
        format!(
            "{}{} {}",
            if self.amount_minor < 0 { "-" } else { "" },
            group_digits(self.amount_minor.unsigned_abs(), self.currency.minor_unit()),
            self.currency.symbol()
        )
        .trim_end()
        .to_string()
    }
}

/// Convert a signed amount in `currency` minor units to whole VND using
/// `1 foreign unit = rate_num / rate_den VND`, rounding half away from zero.
/// VND amounts pass through unchanged.
pub fn convert_to_vnd(
    amount_minor: i64,
    currency: &Currency,
    rate_num: i64,
    rate_den: i64,
) -> Result<i64> {
    if currency.code() == Currency::VND {
        return Ok(amount_minor);
    }
    if rate_num <= 0 || rate_den <= 0 {
        return Err(Error::Other("tỷ giá phải lớn hơn 0".into()));
    }
    let unit = 10_i128.pow(currency.minor_unit());
    let numerator = (amount_minor as i128) * (rate_num as i128);
    let denominator = (rate_den as i128) * unit;
    let negative = numerator < 0;
    let abs_num = numerator.abs();
    let mut rounded = abs_num / denominator;
    if (abs_num % denominator) * 2 >= denominator {
        rounded += 1;
    }
    let signed = if negative { -rounded } else { rounded };
    i64::try_from(signed).map_err(|_| Error::AmountOverflow)
}

/// Parse a user-entered FX rate (VND per 1 foreign unit) into an exact,
/// reduced fraction. Accepts Vietnamese and English separators:
/// `25.400`, `25.400,5`, `25400.5`, `3,512.5`.
pub fn parse_rate_fraction(raw: &str) -> Option<(i64, i64)> {
    let upper = raw.trim().to_uppercase();
    let without_code = upper
        .replace("VND", " ")
        .replace('Đ', " ")
        .replace('₫', " ");
    if without_code.is_empty() || without_code.chars().any(|ch| ch.is_alphabetic()) {
        return None;
    }
    let cleaned: String = without_code
        .chars()
        .filter(|ch| ch.is_ascii_digit() || *ch == '.' || *ch == ',')
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    let last_sep = cleaned.rfind(['.', ',']);
    let sep_count = cleaned.chars().filter(|ch| *ch == '.' || *ch == ',').count();
    let has_dot = cleaned.contains('.');
    let has_comma = cleaned.contains(',');
    let distinct = has_dot && has_comma;

    let (int_part, frac_part) = match last_sep {
        None => (cleaned.as_str(), ""),
        Some(pos) => {
            let digits_after = cleaned[pos + 1..]
                .chars()
                .filter(|ch| ch.is_ascii_digit())
                .count();
            if digits_after == 0 {
                return None;
            }
            let decimal = if distinct {
                true
            } else if sep_count == 1 {
                digits_after != 3 && digits_after <= 6 && pos > 0
            } else {
                false
            };
            if decimal {
                (&cleaned[..pos], &cleaned[pos + 1..])
            } else {
                (cleaned.as_str(), "")
            }
        }
    };

    let int_digits: String = int_part.chars().filter(char::is_ascii_digit).collect();
    let frac_digits: String = frac_part.chars().filter(char::is_ascii_digit).collect();
    if int_digits.is_empty() && frac_digits.is_empty() {
        return None;
    }
    let int_val: i128 = if int_digits.is_empty() {
        0
    } else {
        int_digits.parse().ok()?
    };
    let den = 10_i128.checked_pow(frac_digits.len() as u32)?;
    let frac_val: i128 = if frac_digits.is_empty() {
        0
    } else {
        frac_digits.parse().ok()?
    };
    let mut num = int_val.checked_mul(den)?.checked_add(frac_val)?;
    if num <= 0 {
        return None;
    }
    let mut den = den;
    let mut a = num;
    let mut b = den;
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    let g = a.max(1);
    num /= g;
    den /= g;
    Some((i64::try_from(num).ok()?, i64::try_from(den).ok()?))
}

fn group_digits(value: u64, minor_unit: u32) -> String {
    let factor = 10_u64.pow(minor_unit);
    let major = value / factor;
    let minor = value % factor;

    let mut out = String::new();
    let digits = major.to_string();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    if minor_unit > 0 {
        out.push(',');
        out.push_str(&format!("{:0width$}", minor, width = minor_unit as usize));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn currency_validation() {
        assert_eq!(Currency::new("vnd").unwrap().code(), "VND");
        assert!(Currency::new("VN").is_err());
        assert!(Currency::new("V1D").is_err());
    }

    #[test]
    fn minor_units() {
        assert_eq!(Currency::vnd().minor_unit(), 0);
        assert_eq!(Currency::new("USD").unwrap().minor_unit(), 2);
        assert_eq!(Currency::vnd().parse_units(45_000).unwrap(), 45_000);
        assert_eq!(Currency::new("USD").unwrap().parse_units(12).unwrap(), 1200);
    }

    #[test]
    fn add_and_sub_require_same_currency() {
        let a = Money::vnd(10_000);
        let b = Money::vnd(5_000);
        assert_eq!(a.checked_add(&b).unwrap().amount_minor, 15_000);
        assert_eq!(a.checked_sub(&b).unwrap().amount_minor, 5_000);
        assert!(matches!(
            a.checked_add(&Money::new(1, Currency::new("USD").unwrap())),
            Err(Error::CurrencyMismatch(_, _))
        ));
    }

    #[test]
    fn display_vnd_and_usd() {
        assert_eq!(Money::vnd(1_234_567).display(), "1.234.567 ₫");
        assert_eq!(Money::vnd(-45_000).display(), "-45.000 ₫");
        let usd = Money::new(1_250, Currency::new("USD").unwrap());
        assert_eq!(usd.display(), "12,50 $");
    }

    #[test]
    fn converts_foreign_amounts_to_vnd() {
        let usd = Currency::new("USD").unwrap();
        let cny = Currency::new("CNY").unwrap();
        assert_eq!(convert_to_vnd(1_000, &usd, 25_400, 1).unwrap(), 254_000);
        assert_eq!(convert_to_vnd(-1_000, &usd, 25_400, 1).unwrap(), -254_000);
        assert_eq!(convert_to_vnd(1_000, &cny, 3_512, 1).unwrap(), 35_120);
        // 25.400,5 VND/USD: $10.00 -> 254.005 VND.
        assert_eq!(
            convert_to_vnd(1_000, &usd, 50_801, 2).unwrap(),
            254_005
        );
        // 1 cent * 25.400,5 = 254.005 VND -> rounds half away from zero.
        assert_eq!(convert_to_vnd(1, &usd, 50_801, 2).unwrap(), 254);
        // Rounding on a negative amount keeps the sign.
        assert_eq!(convert_to_vnd(-1, &usd, 50_801, 2).unwrap(), -254);
        assert_eq!(convert_to_vnd(-5_000_000, &Currency::vnd(), 0, 0).unwrap(), -5_000_000);
        assert!(convert_to_vnd(1_000, &usd, 0, 1).is_err());
    }

    #[test]
    fn parses_fx_rate_fractions() {
        assert_eq!(parse_rate_fraction("25400"), Some((25_400, 1)));
        assert_eq!(parse_rate_fraction("25.400"), Some((25_400, 1)));
        assert_eq!(parse_rate_fraction("25 400"), Some((25_400, 1)));
        assert_eq!(parse_rate_fraction("25.400,5"), Some((50_801, 2)));
        assert_eq!(parse_rate_fraction("25400.5"), Some((50_801, 2)));
        assert_eq!(parse_rate_fraction("3,512.5"), Some((7_025, 2)));
        assert_eq!(parse_rate_fraction("3512 VND"), Some((3_512, 1)));
        assert_eq!(parse_rate_fraction("0"), None);
        assert_eq!(parse_rate_fraction("1 USD = 25400"), None);
        assert_eq!(parse_rate_fraction(""), None);
    }
}
