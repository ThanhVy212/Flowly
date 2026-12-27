//! Repositories. Every write updates the current state and appends to `op_log`
//! inside one transaction.

pub mod account;
pub mod budget;
pub mod category;
pub mod import;
pub mod ledger;
pub mod profile;
pub mod raw;
pub mod receipt_image;
pub mod recurring;
pub mod transaction;

use rusqlite::Row;
use rusqlite::types::Type;
use uuid::Uuid;

use crate::error::{Result, StorageError};

pub use account::NewAccount;
pub use budget::{Budget, NewBudget};
pub use category::Category;
pub use import::{ImportBatch, NewImportBatch, NewImportProfile};
pub use ledger::Ledger;
pub use profile::{NewCheckpoint, NewSourceProfile, SourceProfile};
pub use raw::{InsertOutcome, NewRawEvent, ParseState, ParseStatus};
pub use receipt_image::{ReceiptImage, ReceiptImageInfo};
pub use recurring::{NewRecurring, Recurring};
pub use transaction::{NewTransaction, NewTransfer, TransactionEdit, TxnOrder, TxnQuery, TxnSort};

pub(crate) fn get_uuid(row: &Row<'_>, name: &str) -> rusqlite::Result<Uuid> {
    let raw: String = row.get(name)?;
    Uuid::parse_str(&raw)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, Box::new(e)))
}

pub(crate) fn get_opt_uuid(row: &Row<'_>, name: &str) -> rusqlite::Result<Option<Uuid>> {
    let raw: Option<String> = row.get(name)?;
    match raw {
        None => Ok(None),
        Some(s) => Uuid::parse_str(&s)
            .map(Some)
            .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, Box::new(e))),
    }
}

pub(crate) fn parse_enum<T>(raw: &str, name: &str) -> rusqlite::Result<T>
where
    T: std::str::FromStr<Err = xu_domain::Error>,
{
    raw.parse().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            Type::Text,
            Box::new(StorageError::Other(format!("{name}: {e}"))),
        )
    })
}

pub(crate) fn to_json<T: serde::Serialize>(value: &T) -> Result<serde_json::Value> {
    serde_json::to_value(value).map_err(|e| StorageError::Other(format!("serialize payload: {e}")))
}
