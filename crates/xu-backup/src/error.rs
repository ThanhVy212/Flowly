use thiserror::Error;

#[derive(Debug, Error)]
pub enum BackupError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("db error: {0}")]
    Sql(#[from] rusqlite::Error),

    #[error("storage error: {0}")]
    Storage(#[from] xu_storage::StorageError),

    #[error("bad password or corrupted backup (authentication failed)")]
    Authentication,

    #[error("not a Xu backup file")]
    NotABackup,

    #[error("unsupported backup format version {0} (this build supports {1})")]
    UnsupportedVersion(u32, u32),

    #[error("corrupted backup: {0}")]
    Corrupted(String),

    #[error("backup password must be at least {0} characters")]
    WeakPassword(usize),

    #[error("{0}")]
    Other(String),
}

impl From<argon2::Error> for BackupError {
    fn from(err: argon2::Error) -> Self {
        BackupError::Other(format!("kdf error: {err}"))
    }
}

pub type Result<T> = std::result::Result<T, BackupError>;
