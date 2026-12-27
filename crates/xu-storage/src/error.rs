use rusqlite::Connection;

/// Map a raw SQLite/Rusqlite error into the storage error type.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("domain error: {0}")]
    Domain(#[from] xu_domain::Error),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("invalid database key: expected 64 hex characters (32 bytes)")]
    InvalidKey,

    #[error("database is not encrypted: SQLCipher was not compiled in")]
    NotEncrypted,

    #[error("wrong database key or corrupted database")]
    BadKey,

    #[error("not found: {0}")]
    NotFound(String),

    #[error("duplicate: {0}")]
    Duplicate(String),

    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, StorageError>;

impl From<time::error::Format> for StorageError {
    fn from(err: time::error::Format) -> Self {
        StorageError::Other(err.to_string())
    }
}

fn _assert_send(_: &Connection) {}
