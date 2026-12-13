use rusqlite::OptionalExtension;
use uuid::Uuid;
use xu_domain::timeutil::now_utc;

use crate::db::Db;
use crate::error::{Result, StorageError};
use crate::repo::to_json;

#[derive(Clone, Debug)]
pub struct NewImportBatch {
    pub account_id: Uuid,
    pub source: String,
    pub file_name: Option<String>,
    pub file_hash: String,
    pub profile_id: Option<Uuid>,
}

#[derive(Clone, Debug)]
pub struct ImportBatch {
    pub id: Uuid,
    pub account_id: Option<Uuid>,
    pub source: String,
    pub file_name: Option<String>,
    pub file_hash: String,
    pub row_count: i64,
    pub status: String,
    pub error: Option<String>,
    pub imported_at: String,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct NewImportProfile {
    pub bank: String,
    pub format: String,
    pub column_map_json: String,
    pub date_format: Option<String>,
    pub amount_convention: Option<String>,
}

impl Db {
    pub fn create_import_batch(&self, ledger_id: Uuid, new: NewImportBatch) -> Result<Uuid> {
        let id = Uuid::now_v7();
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "INSERT INTO import_batches
               (id, ledger_id, account_id, source, file_name, file_hash, profile_id,
                imported_at, row_count, status, created_at, updated_at, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, 'preview', ?8, ?9, ?10)",
            rusqlite::params![
                id.to_string(),
                ledger_id.to_string(),
                new.account_id.to_string(),
                new.source,
                new.file_name,
                new.file_hash,
                new.profile_id.map(|v| v.to_string()),
                now_utc(),
                hlc.to_string(),
                self.device_id(),
            ],
        )?;
        self.append_op(
            &tx,
            ledger_id,
            &hlc,
            "import_batch",
            id,
            "create",
            &serde_json::json!({
                "account_id": new.account_id,
                "source": new.source,
                "file_hash": new.file_hash,
                "status": "preview",
            }),
        )?;
        tx.commit()?;
        Ok(id)
    }

    pub fn finish_import_batch(
        &self,
        id: Uuid,
        status: &str,
        row_count: i64,
        error: Option<&str>,
    ) -> Result<()> {
        let batch = self
            .get_import_batch(id)?
            .ok_or_else(|| StorageError::NotFound(format!("import batch {id}")))?;
        let hlc = self.next_hlc()?;
        let ledger_id = self.ledger_of_import_batch(id)?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE import_batches
             SET status = ?1, row_count = ?2, error = ?3, updated_at = ?4, device_id = ?5
             WHERE id = ?6",
            rusqlite::params![
                status,
                row_count,
                error,
                hlc.to_string(),
                self.device_id(),
                id.to_string()
            ],
        )?;
        self.append_op(
            &tx,
            ledger_id,
            &hlc,
            "import_batch",
            id,
            "patch",
            &serde_json::json!({ "status": status, "row_count": row_count, "error": error }),
        )?;
        tx.commit()?;
        let _ = batch;
        Ok(())
    }

    pub fn get_import_batch(&self, id: Uuid) -> Result<Option<ImportBatch>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, account_id, source, file_name, file_hash, row_count, status,
                        error, imported_at
                 FROM import_batches WHERE id = ?1",
                [id.to_string()],
                map_batch,
            )
            .optional()?)
    }

    pub fn list_import_batches(&self, ledger_id: Uuid, limit: u32) -> Result<Vec<ImportBatch>> {
        let mut stmt = self.conn().prepare(
            "SELECT id, account_id, source, file_name, file_hash, row_count, status,
                    error, imported_at
             FROM import_batches WHERE ledger_id = ?1
             ORDER BY imported_at DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(
            rusqlite::params![ledger_id.to_string(), i64::from(limit)],
            map_batch,
        )?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn import_fingerprint_exists(&self, account_id: Uuid, fingerprint: &str) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS(
               SELECT 1 FROM transactions
               WHERE account_id = ?1 AND import_fingerprint = ?2 AND deleted_at IS NULL
             )",
            rusqlite::params![account_id.to_string(), fingerprint],
            |row| row.get(0),
        )?)
    }

    /// Soft-delete every transaction created by a batch, then mark the batch undone.
    pub fn undo_import_batch(&self, id: Uuid) -> Result<usize> {
        let ledger_id = self.ledger_of_import_batch(id)?;
        let ids: Vec<String> = {
            let mut stmt = self.conn().prepare(
                "SELECT id FROM transactions
                 WHERE import_batch_id = ?1 AND deleted_at IS NULL",
            )?;
            let rows = stmt.query_map([id.to_string()], |row| row.get::<_, String>(0))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };

        let mut undone = 0;
        for raw in ids {
            let txn_id = Uuid::parse_str(&raw).map_err(|e| StorageError::Other(e.to_string()))?;
            let hlc = self.next_hlc()?;
            let tx = self.conn().unchecked_transaction()?;
            tx.execute(
                "UPDATE transactions SET deleted_at = ?1, updated_at = ?1, device_id = ?2
                 WHERE id = ?3",
                rusqlite::params![hlc.to_string(), self.device_id(), txn_id.to_string()],
            )?;
            self.append_op(
                &tx,
                ledger_id,
                &hlc,
                "transaction",
                txn_id,
                "delete",
                &serde_json::json!({ "reason": "import_undo", "batch_id": id }),
            )?;
            tx.commit()?;
            undone += 1;
        }
        self.finish_import_batch(id, "undone", undone as i64, None)?;
        Ok(undone)
    }

    pub fn create_import_profile(&self, ledger_id: Uuid, new: NewImportProfile) -> Result<Uuid> {
        let id = Uuid::now_v7();
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "INSERT INTO import_profiles
               (id, ledger_id, bank, format, column_map_json, date_format, amount_convention,
                created_at, updated_at, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            rusqlite::params![
                id.to_string(),
                ledger_id.to_string(),
                new.bank,
                new.format,
                new.column_map_json,
                new.date_format,
                new.amount_convention,
                now_utc(),
                hlc.to_string(),
                self.device_id(),
            ],
        )?;
        self.append_op(
            &tx,
            ledger_id,
            &hlc,
            "import_profile",
            id,
            "create",
            &to_json(&new)?,
        )?;
        tx.commit()?;
        Ok(id)
    }

    fn ledger_of_import_batch(&self, id: Uuid) -> Result<Uuid> {
        let raw: String = self.conn().query_row(
            "SELECT ledger_id FROM import_batches WHERE id = ?1",
            [id.to_string()],
            |row| row.get(0),
        )?;
        Uuid::parse_str(&raw).map_err(|e| StorageError::Other(e.to_string()))
    }
}

fn map_batch(row: &rusqlite::Row<'_>) -> rusqlite::Result<ImportBatch> {
    Ok(ImportBatch {
        id: crate::repo::get_uuid(row, "id")?,
        account_id: crate::repo::get_opt_uuid(row, "account_id")?,
        source: row.get("source")?,
        file_name: row.get("file_name")?,
        file_hash: row.get("file_hash")?,
        row_count: row.get("row_count")?,
        status: row.get("status")?,
        error: row.get("error")?,
        imported_at: row.get("imported_at")?,
    })
}
