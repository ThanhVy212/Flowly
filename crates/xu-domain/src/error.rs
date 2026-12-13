//! Error type shared by the domain layer.

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid currency code: {0}")]
    InvalidCurrency(String),

    #[error("currency mismatch: {0} vs {1}")]
    CurrencyMismatch(String, String),

    #[error("amount overflow")]
    AmountOverflow,

    #[error("invalid HLC: {0}")]
    InvalidHlc(String),

    #[error("invalid date/time: {0}")]
    InvalidDateTime(String),

    #[error("invalid transfer pair: {0}")]
    InvalidTransfer(String),

    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;
