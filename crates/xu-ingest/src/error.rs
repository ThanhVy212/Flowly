#[derive(Debug, thiserror::Error)]
pub enum IngestError {
    #[error("storage error: {0}")]
    Storage(#[from] xu_storage::StorageError),

    #[error("domain error: {0}")]
    Domain(#[from] xu_domain::Error),

    #[error("template error: {0}")]
    Template(String),

    #[error("csv error: {0}")]
    Csv(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, IngestError>;
