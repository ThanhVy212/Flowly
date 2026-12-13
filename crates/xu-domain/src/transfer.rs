//! Internal transfer pairs: equal and opposite within one currency, or an
//! explicit rate for cross-currency transfers.

use serde::{Deserialize, Serialize};

use crate::money::Currency;
use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rate {
    /// Number of `quote` units per one `base` unit, as a reduced fraction.
    pub num: i64,
    pub den: i64,
}

impl Rate {
    pub fn new(num: i64, den: i64) -> Result<Self> {
        if den == 0 || num <= 0 {
            return Err(Error::InvalidTransfer("rate must be positive".into()));
        }
        let g = gcd(num, den);
        Ok(Self {
            num: num / g,
            den: den / g,
        })
    }

    pub fn as_f64(&self) -> f64 {
        self.num as f64 / self.den as f64
    }
}

fn gcd(a: i64, b: i64) -> i64 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a.max(1)
}

/// Validate the two legs of an internal transfer.
///
/// * Same currency: the amounts must be exactly equal and opposite; `Ok(None)`.
/// * Different currencies: both legs keep their real amounts and the actual rate
///   is derived as `|to| / |from|`.
pub fn validate_pair(
    from_amount_minor: i64,
    from_currency: &Currency,
    to_amount_minor: i64,
    to_currency: &Currency,
) -> Result<Option<Rate>> {
    if from_amount_minor == 0 || to_amount_minor == 0 {
        return Err(Error::InvalidTransfer(
            "transfer legs must be non-zero".into(),
        ));
    }
    if from_amount_minor.signum() == to_amount_minor.signum() {
        return Err(Error::InvalidTransfer(
            "transfer legs must have opposite signs".into(),
        ));
    }
    if from_currency == to_currency {
        let sum = from_amount_minor
            .checked_add(to_amount_minor)
            .ok_or(Error::AmountOverflow)?;
        if sum != 0 {
            return Err(Error::InvalidTransfer(format!(
                "same-currency transfer legs must sum to zero, got {sum}"
            )));
        }
        return Ok(None);
    }
    Ok(Some(Rate::new(
        to_amount_minor.abs(),
        from_amount_minor.abs(),
    )?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_currency_must_net_to_zero() {
        let vnd = Currency::vnd();
        assert_eq!(
            validate_pair(-1_000_000, &vnd, 1_000_000, &vnd).unwrap(),
            None
        );
        assert!(validate_pair(-1_000_000, &vnd, 900_000, &vnd).is_err());
    }

    #[test]
    fn opposite_signs_required() {
        let vnd = Currency::vnd();
        assert!(validate_pair(1_000, &vnd, 1_000, &vnd).is_err());
        assert!(validate_pair(0, &vnd, 0, &vnd).is_err());
    }

    #[test]
    fn cross_currency_rate_is_reduced() {
        let vnd = Currency::vnd();
        let usd = Currency::new("USD").unwrap();
        let rate = validate_pair(-2_500_000, &vnd, 10_000, &usd)
            .unwrap()
            .unwrap();
        assert_eq!(rate, Rate { num: 1, den: 250 });
        assert!((rate.as_f64() - 0.004).abs() < 1e-12);
    }
}
