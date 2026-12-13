use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// ISO-4217-like currency code, stored uppercase.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Currency(String);

impl Currency {
    pub const VND: &'static str = "VND";
    pub const USD: &'static str = "USD";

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
}
