use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::money::{Currency, Money};
use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pending,
    Confirmed,
}

impl Status {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Confirmed => "confirmed",
        }
    }
}

impl std::str::FromStr for Status {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "pending" => Ok(Self::Pending),
            "confirmed" => Ok(Self::Confirmed),
            other => Err(Error::Other(format!("unknown status: {other}"))),
        }
    }
}

/// Where a transaction record came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Manual,
    Sms,
    Email,
    Wallet,
    Api,
    Import,
    Ocr,
}

impl Source {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Sms => "sms",
            Self::Email => "email",
            Self::Wallet => "wallet",
            Self::Api => "api",
            Self::Import => "import",
            Self::Ocr => "ocr",
        }
    }
}

impl std::str::FromStr for Source {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "manual" => Ok(Self::Manual),
            "sms" => Ok(Self::Sms),
            "email" => Ok(Self::Email),
            "wallet" => Ok(Self::Wallet),
            "api" => Ok(Self::Api),
            "import" => Ok(Self::Import),
            "ocr" => Ok(Self::Ocr),
            other => Err(Error::Other(format!("unknown source: {other}"))),
        }
    }
}

/// Whether a transaction belongs to the user's personal life or to their
/// business/company spending (plan-v3 §4.9, added in schema v2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpenseScope {
    Personal,
    Business,
}

impl ExpenseScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Business => "business",
        }
    }
}

impl std::str::FromStr for ExpenseScope {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "personal" => Ok(Self::Personal),
            "business" => Ok(Self::Business),
            other => Err(Error::Other(format!("unknown expense scope: {other}"))),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Bank,
    Momo,
    Vnpay,
    ApplePay,
    Qr,
    Pos,
    Cash,
    Card,
    Other,
}

impl Channel {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Bank => "bank",
            Self::Momo => "momo",
            Self::Vnpay => "vnpay",
            Self::ApplePay => "apple_pay",
            Self::Qr => "qr",
            Self::Pos => "pos",
            Self::Cash => "cash",
            Self::Card => "card",
            Self::Other => "other",
        }
    }
}

impl std::str::FromStr for Channel {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "bank" => Ok(Self::Bank),
            "momo" => Ok(Self::Momo),
            "vnpay" => Ok(Self::Vnpay),
            "apple_pay" => Ok(Self::ApplePay),
            "qr" => Ok(Self::Qr),
            "pos" => Ok(Self::Pos),
            "cash" => Ok(Self::Cash),
            "card" => Ok(Self::Card),
            "other" => Ok(Self::Other),
            other => Err(Error::Other(format!("unknown channel: {other}"))),
        }
    }
}

/// One expense line read from a receipt (name, quantity, unit price, line total).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailItem {
    /// Item / product name as printed (may be empty when OCR lost it).
    #[serde(default)]
    pub name: String,
    /// Printed quantity, kept as text because it can be `0.87` kg or `2`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantity: Option<String>,
    /// Unit price in the transaction currency's minor units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_price_minor: Option<i64>,
    /// Line total in the transaction currency's minor units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount_minor: Option<i64>,
    /// VAT on this line when the receipt prints it separately.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vat_minor: Option<i64>,
    /// Printed VAT rate of this line, e.g. `8%` (Bách Hóa Xanh style).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vat_rate: Option<String>,
    /// Saving on this line when the receipt prints a struck-through list price
    /// next to the paid price (list price - paid price, times quantity).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discount_minor: Option<i64>,
    /// Extra note, e.g. the raw OCR row this item came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
}

/// A labelled value captured from a receipt, bank notification or statement
/// row (for statements this keeps every column of the original row).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailField {
    pub label: String,
    pub value: String,
}

/// Structured detail logged alongside a transaction. Serialized into
/// `transactions.details_json` (schema v4).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionDetails {
    /// `receipt`, `notification`, `statement`, `message`, ...
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<DetailItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<DetailField>,
    /// Full original text/content (OCR output, pasted notification, raw row).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_text: Option<String>,
    /// Origin label, e.g. OCR engine language, bank/profile or file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

impl TransactionDetails {
    pub fn is_empty(&self) -> bool {
        self.kind.is_none()
            && self.items.is_empty()
            && self.fields.is_empty()
            && self.raw_text.as_deref().is_none_or(str::is_empty)
            && self.source.is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transaction {
    pub id: Uuid,
    pub ledger_id: Uuid,
    pub account_id: Uuid,
    /// Positive = money in, negative = money out. Integer minor units in `currency`.
    pub amount_minor: i64,
    pub currency: String,
    /// Signed VND value summarised by every report (equals `amount_minor` for
    /// VND rows). Schema v3.
    pub base_amount_minor: i64,
    /// Snapshot rate for non-VND rows: 1 foreign unit = num/den VND. Schema v3.
    pub fx_rate_num: Option<i64>,
    pub fx_rate_den: Option<i64>,
    /// `None` = not classified yet. Schema v2.
    pub scope: Option<ExpenseScope>,
    pub business_party: Option<String>,
    pub invoice_number: Option<String>,
    /// VAT included in `amount_minor` (never added on top). Schema v2.
    pub vat_minor: Option<i64>,
    pub reimbursable: bool,
    pub reported_at: Option<String>,
    pub occurred_at: String,
    pub occurred_date: String,
    pub category_id: Option<Uuid>,
    pub merchant_id: Option<Uuid>,
    pub note: Option<String>,
    /// JSON-encoded [`TransactionDetails`] (schema v4). `None` for old/manual rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details_json: Option<String>,
    pub status: Status,
    pub source: Source,
    pub sources_json: String,
    pub channel: Option<Channel>,
    pub external_ref: Option<String>,
    pub balance_after_minor: Option<i64>,
    pub transfer_group_id: Option<Uuid>,
    pub suspected_duplicate_of: Option<Uuid>,
    pub merged_into_id: Option<Uuid>,
    pub raw_event_id: Option<Uuid>,
    pub import_batch_id: Option<Uuid>,
    pub payment_instrument_id: Option<Uuid>,
    pub goal_id: Option<Uuid>,
    pub created_at: String,
    pub updated_at: String,
    pub device_id: String,
    pub deleted_at: Option<String>,
}

impl Transaction {
    /// Parses `details_json` into structured details, ignoring malformed JSON.
    pub fn details(&self) -> Option<TransactionDetails> {
        self.details_json
            .as_deref()
            .and_then(|raw| serde_json::from_str(raw).ok())
    }

    pub fn money(&self) -> Result<Money> {
        Ok(Money::new(
            self.amount_minor,
            Currency::new(&self.currency)?,
        ))
    }

    pub fn is_transfer(&self) -> bool {
        self.transfer_group_id.is_some()
    }

    pub fn counts_toward_balance(&self) -> bool {
        self.status == Status::Confirmed && self.deleted_at.is_none()
    }

    pub fn counts_toward_cashflow(&self) -> bool {
        self.counts_toward_balance() && !self.is_transfer()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enum_roundtrips() {
        for s in ["manual", "sms", "email", "wallet", "api", "import", "ocr"] {
            assert_eq!(s.parse::<Source>().unwrap().as_str(), s);
        }
        for s in ["pending", "confirmed"] {
            assert_eq!(s.parse::<Status>().unwrap().as_str(), s);
        }
        for s in [
            "bank",
            "momo",
            "vnpay",
            "apple_pay",
            "qr",
            "pos",
            "cash",
            "card",
            "other",
        ] {
            assert_eq!(s.parse::<Channel>().unwrap().as_str(), s);
        }
        for s in ["personal", "business"] {
            assert_eq!(s.parse::<ExpenseScope>().unwrap().as_str(), s);
        }
    }

    #[test]
    fn balance_and_cashflow_rules() {
        let mut txn = Transaction {
            id: Uuid::now_v7(),
            ledger_id: Uuid::now_v7(),
            account_id: Uuid::now_v7(),
            amount_minor: -45_000,
            currency: "VND".into(),
            base_amount_minor: -45_000,
            fx_rate_num: None,
            fx_rate_den: None,
            scope: None,
            business_party: None,
            invoice_number: None,
            vat_minor: None,
            reimbursable: false,
            reported_at: None,
            occurred_at: "2026-12-12T00:00:00.000000Z".into(),
            occurred_date: "2026-12-12".into(),
            category_id: None,
            merchant_id: None,
            note: None,
            details_json: None,
            status: Status::Pending,
            source: Source::Manual,
            sources_json: "[]".into(),
            channel: None,
            external_ref: None,
            balance_after_minor: None,
            transfer_group_id: None,
            suspected_duplicate_of: None,
            merged_into_id: None,
            raw_event_id: None,
            import_batch_id: None,
            payment_instrument_id: None,
            goal_id: None,
            created_at: String::new(),
            updated_at: String::new(),
            device_id: "d".into(),
            deleted_at: None,
        };
        assert!(!txn.counts_toward_balance());
        txn.status = Status::Confirmed;
        assert!(txn.counts_toward_balance());
        txn.transfer_group_id = Some(Uuid::now_v7());
        assert!(txn.counts_toward_balance());
        assert!(!txn.counts_toward_cashflow());
    }
}
