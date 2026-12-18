//! Ingest pipeline: raw events, TOML parsers, statement imports, dedup.
//!
//! The real bank formats are **unverified assumptions** until Phase 0 collects
//! sanitised samples (plan-v3 §4.1). The engine is real; the templates in
//! `packs/vn/` carry their own `status` field.

pub mod amount;
pub mod error;
pub mod notification;
pub mod service;
pub mod statement;
pub mod template;

pub use error::{IngestError, Result};
pub use notification::{
    NotificationBatchItem, ParsedNotification, parse_notification, parse_notifications,
};
pub use service::{ImportSummary, Ingestor, MessageIngest};
pub use statement::{
    AmountConvention, ColumnMap, StatementHead, StatementProfile, StatementRead, StatementRow,
    StatementRowError, peek_statement, peek_statement_file, peek_statement_with_delimiter,
    read_statement_file,
};
pub use template::{CompiledTemplate, Direction, ParseOutcome, ParsedTransaction, Template};
