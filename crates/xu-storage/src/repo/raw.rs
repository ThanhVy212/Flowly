use rusqlite::OptionalExtension;
use uuid::Uuid;
use xu_domain::timeutil::now_utc;

use crate::db::Db;
use crate::error::{Result, StorageError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseStatus {
    Full,
    Partial,
    Failed,
    Skipped,
}

impl ParseStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Partial => "partial",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }
}

impl std::str::FromStr for ParseStatus {
    type Err = StorageError;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "full" => Ok(Self::Full),
            "partial" => Ok(Self::Partial),
            "failed" => Ok(Self::Failed),
            "skipped" => Ok(Self::Skipped),
            other => Err(StorageError::Other(format!(
                "unknown parse status: {other}"
            ))),
        }
    }
}

#[derive(Clone, Debug)]
pub struct NewRawEvent {
    pub ledger_id: Uuid,
    pub source: String,
    pub sender: Option<String>,
    pub external_id: Option<String>,
    pub content_hash: String,
    pub payload: String,
    pub received_at: String,
    pub parser_id: Option<String>,
    pub import_batch_id: Option<Uuid>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InsertOutcome {
    Inserted(Uuid),
    Duplicate,
}

#[derive(Clone, Debug)]
pub struct ParseState {
    pub raw_event_id: Uuid,
    pub parse_status: ParseStatus,
    pub parser_id: Option<String>,
    pub parser_version: Option<String>,
    pub error: Option<String>,
    pub parsed_at: Option<String>,
}

impl Db {
    /// Idempotent raw-event insert: unique `(source, external_id)` or
    /// `(source, content_hash)` when no external id exists.
    pub fn insert_raw_event(&self, event: NewRawEvent) -> Result<InsertOutcome> {
        let id = Uuid::now_v7();
        let changed = self.conn().execute(
            "INSERT OR IGNORE INTO raw_events
               (id, ledger_id, source, sender, external_id, content_hash, payload,
                received_at, parser_id, import_batch_id, created_at, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            rusqlite::params![
                id.to_string(),
                event.ledger_id.to_string(),
                event.source,
                event.sender,
                event.external_id,
                event.content_hash,
                event.payload,
                event.received_at,
                event.parser_id,
                event.import_batch_id.map(|v| v.to_string()),
                now_utc(),
                self.device_id(),
            ],
        )?;
        if changed == 0 {
            Ok(InsertOutcome::Duplicate)
        } else {
            Ok(InsertOutcome::Inserted(id))
        }
    }

    pub fn set_parse_state(&self, state: &ParseState) -> Result<()> {
        let hlc = self.next_hlc()?;
        self.conn().execute(
            "INSERT INTO raw_event_parse_state
               (raw_event_id, parse_status, parser_id, parser_version, error, parsed_at,
                updated_at, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(raw_event_id) DO UPDATE SET
               parse_status = excluded.parse_status,
               parser_id = excluded.parser_id,
               parser_version = excluded.parser_version,
               error = excluded.error,
               parsed_at = excluded.parsed_at,
               updated_at = excluded.updated_at,
               device_id = excluded.device_id",
            rusqlite::params![
                state.raw_event_id.to_string(),
                state.parse_status.as_str(),
                state.parser_id,
                state.parser_version,
                state.error,
                state.parsed_at,
                hlc.to_string(),
                self.device_id(),
            ],
        )?;
        Ok(())
    }

    pub fn get_parse_state(&self, raw_event_id: Uuid) -> Result<Option<ParseState>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT raw_event_id, parse_status, parser_id, parser_version, error, parsed_at
                 FROM raw_event_parse_state WHERE raw_event_id = ?1",
                [raw_event_id.to_string()],
                |row| {
                    let status: String = row.get("parse_status")?;
                    Ok(ParseState {
                        raw_event_id: crate::repo::get_uuid(row, "raw_event_id")?,
                        parse_status: status.parse().map_err(|_| {
                            rusqlite::Error::FromSqlConversionFailure(
                                0,
                                rusqlite::types::Type::Text,
                                Box::new(StorageError::Other("parse_status".into())),
                            )
                        })?,
                        parser_id: row.get("parser_id")?,
                        parser_version: row.get("parser_version")?,
                        error: row.get("error")?,
                        parsed_at: row.get("parsed_at")?,
                    })
                },
            )
            .optional()?)
    }

    pub fn raw_event_count(&self, ledger_id: Uuid) -> Result<i64> {
        Ok(self.conn().query_row(
            "SELECT count(*) FROM raw_events WHERE ledger_id = ?1",
            [ledger_id.to_string()],
            |row| row.get(0),
        )?)
    }
}
