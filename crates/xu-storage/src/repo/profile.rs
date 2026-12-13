use rusqlite::OptionalExtension;
use uuid::Uuid;
use xu_domain::timeutil::now_utc;

use crate::db::Db;
use crate::error::{Result, StorageError};
use crate::repo::to_json;

#[derive(Clone, Debug, serde::Serialize)]
pub struct NewSourceProfile {
    pub account_id: Uuid,
    pub source: String,
    pub mode: String,
    pub sender: Option<String>,
    pub coverage: String,
    pub config_json: String,
}

#[derive(Clone, Debug)]
pub struct SourceProfile {
    pub id: Uuid,
    pub account_id: Uuid,
    pub source: String,
    pub mode: String,
    pub sender: Option<String>,
    pub coverage: String,
    pub last_sync_at: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct NewCheckpoint {
    pub account_id: Uuid,
    pub as_of: String,
    pub balance_minor: i64,
    pub currency: String,
    pub source: String,
    pub import_batch_id: Option<Uuid>,
}

impl Db {
    /// Upsert by `(account_id, source)` (partial unique index in schema).
    pub fn upsert_source_profile(&self, ledger_id: Uuid, new: NewSourceProfile) -> Result<Uuid> {
        let existing: Option<String> = self
            .conn()
            .query_row(
                "SELECT id FROM account_source_profiles
                 WHERE account_id = ?1 AND source = ?2 AND deleted_at IS NULL",
                rusqlite::params![new.account_id.to_string(), new.source],
                |row| row.get(0),
            )
            .optional()?;
        let hlc = self.next_hlc()?;
        let is_new = existing.is_none();
        let id = match existing {
            Some(raw) => Uuid::parse_str(&raw).map_err(|e| StorageError::Other(e.to_string()))?,
            None => Uuid::now_v7(),
        };
        let tx = self.conn().unchecked_transaction()?;
        if is_new {
            tx.execute(
                "INSERT INTO account_source_profiles
                   (id, ledger_id, account_id, source, mode, sender, coverage, config_json,
                    created_at, updated_at, device_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                rusqlite::params![
                    id.to_string(),
                    ledger_id.to_string(),
                    new.account_id.to_string(),
                    new.source,
                    new.mode,
                    new.sender,
                    new.coverage,
                    new.config_json,
                    now_utc(),
                    hlc.to_string(),
                    self.device_id(),
                ],
            )?;
        } else {
            tx.execute(
                "UPDATE account_source_profiles
                 SET mode = ?1, sender = ?2, coverage = ?3, config_json = ?4,
                     updated_at = ?5, device_id = ?6
                 WHERE id = ?7",
                rusqlite::params![
                    new.mode,
                    new.sender,
                    new.coverage,
                    new.config_json,
                    hlc.to_string(),
                    self.device_id(),
                    id.to_string()
                ],
            )?;
        }
        self.append_op(
            &tx,
            ledger_id,
            &hlc,
            "account_source_profile",
            id,
            if is_new { "create" } else { "patch" },
            &to_json(&new)?,
        )?;
        tx.commit()?;
        Ok(id)
    }

    pub fn list_source_profiles(&self, ledger_id: Uuid) -> Result<Vec<SourceProfile>> {
        let mut stmt = self.conn().prepare(
            "SELECT id, account_id, source, mode, sender, coverage, last_sync_at
             FROM account_source_profiles
             WHERE ledger_id = ?1 AND deleted_at IS NULL
             ORDER BY source",
        )?;
        let rows = stmt.query_map([ledger_id.to_string()], |row| {
            Ok(SourceProfile {
                id: crate::repo::get_uuid(row, "id")?,
                account_id: crate::repo::get_uuid(row, "account_id")?,
                source: row.get("source")?,
                mode: row.get("mode")?,
                sender: row.get("sender")?,
                coverage: row.get("coverage")?,
                last_sync_at: row.get("last_sync_at")?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn touch_source_profile(&self, account_id: Uuid, source: &str, at: &str) -> Result<()> {
        self.conn().execute(
            "UPDATE account_source_profiles SET last_sync_at = ?1
             WHERE account_id = ?2 AND source = ?3 AND deleted_at IS NULL",
            rusqlite::params![at, account_id.to_string(), source],
        )?;
        Ok(())
    }

    /// Records a real balance for `(account, as_of, source)`. Repeated entries
    /// for the same day update the existing row instead of failing the unique
    /// index, so a corrected statement balance can be re-entered.
    pub fn insert_checkpoint(&self, ledger_id: Uuid, new: NewCheckpoint) -> Result<Uuid> {
        let existing: Option<String> = self
            .conn()
            .query_row(
                "SELECT id FROM balance_checkpoints
                 WHERE account_id = ?1 AND as_of = ?2 AND source = ?3 AND deleted_at IS NULL",
                rusqlite::params![new.account_id.to_string(), new.as_of, new.source],
                |row| row.get(0),
            )
            .optional()?;
        let is_new = existing.is_none();
        let id = match existing {
            Some(raw) => Uuid::parse_str(&raw).map_err(|e| StorageError::Other(e.to_string()))?,
            None => Uuid::now_v7(),
        };
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        if is_new {
            tx.execute(
                "INSERT INTO balance_checkpoints
                   (id, ledger_id, account_id, as_of, balance_minor, currency, source,
                    statement_import_id, created_at, updated_at, device_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                rusqlite::params![
                    id.to_string(),
                    ledger_id.to_string(),
                    new.account_id.to_string(),
                    new.as_of,
                    new.balance_minor,
                    new.currency,
                    new.source,
                    new.import_batch_id.map(|v| v.to_string()),
                    now_utc(),
                    hlc.to_string(),
                    self.device_id(),
                ],
            )?;
        } else {
            tx.execute(
                "UPDATE balance_checkpoints
                 SET balance_minor = ?1, currency = ?2, statement_import_id = ?3,
                     updated_at = ?4, device_id = ?5
                 WHERE id = ?6",
                rusqlite::params![
                    new.balance_minor,
                    new.currency,
                    new.import_batch_id.map(|v| v.to_string()),
                    hlc.to_string(),
                    self.device_id(),
                    id.to_string(),
                ],
            )?;
        }
        self.append_op(
            &tx,
            ledger_id,
            &hlc,
            "balance_checkpoint",
            id,
            if is_new { "create" } else { "patch" },
            &to_json(&new)?,
        )?;
        tx.commit()?;
        Ok(id)
    }

    /// Latest checkpoint for an account: `(as_of, balance_minor, currency)`.
    pub fn latest_checkpoint(&self, account_id: Uuid) -> Result<Option<(String, i64, String)>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT as_of, balance_minor, currency FROM balance_checkpoints
                 WHERE account_id = ?1 AND deleted_at IS NULL
                 ORDER BY as_of DESC LIMIT 1",
                [account_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?)
    }
}
