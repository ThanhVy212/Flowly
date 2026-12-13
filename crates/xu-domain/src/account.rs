use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountType {
    Cash,
    Bank,
    Ewallet,
    CreditCard,
    Savings,
}

impl AccountType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Cash => "cash",
            Self::Bank => "bank",
            Self::Ewallet => "ewallet",
            Self::CreditCard => "credit_card",
            Self::Savings => "savings",
        }
    }
}

impl std::str::FromStr for AccountType {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "cash" => Ok(Self::Cash),
            "bank" => Ok(Self::Bank),
            "ewallet" => Ok(Self::Ewallet),
            "credit_card" => Ok(Self::CreditCard),
            "savings" => Ok(Self::Savings),
            other => Err(Error::Other(format!("unknown account type: {other}"))),
        }
    }
}

impl std::fmt::Display for AccountType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: Uuid,
    pub ledger_id: Uuid,
    pub name: String,
    pub account_type: AccountType,
    pub currency: String,
    pub opening_balance_minor: i64,
    pub opening_date: String,
    pub institution: Option<String>,
    pub last4: Option<String>,
    pub is_archived: bool,
    pub created_at: String,
    pub updated_at: String,
    pub device_id: String,
    pub deleted_at: Option<String>,
}

/// Balance rule (plan-v3 §3.4): opening balance plus confirmed, non-deleted
/// transactions only. Pending transactions never move the balance.
pub fn compute_balance(
    opening_balance_minor: i64,
    confirmed_amounts: impl IntoIterator<Item = i64>,
) -> Result<i64> {
    let mut balance = opening_balance_minor;
    for amount in confirmed_amounts {
        balance = balance.checked_add(amount).ok_or(Error::AmountOverflow)?;
    }
    Ok(balance)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balance_accumulates_signed_amounts() {
        assert_eq!(
            compute_balance(100_000, [50_000, -20_000, -30_000]).unwrap(),
            100_000
        );
        assert_eq!(compute_balance(0, [-10_000]).unwrap(), -10_000);
    }

    #[test]
    fn account_type_roundtrip() {
        for t in ["cash", "bank", "ewallet", "credit_card", "savings"] {
            assert_eq!(t.parse::<AccountType>().unwrap().as_str(), t);
        }
    }
}
