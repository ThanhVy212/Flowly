use std::collections::HashSet;

use rusqlite::OptionalExtension;
use uuid::Uuid;
use xu_domain::timeutil::now_utc;

use crate::db::Db;
use crate::error::{Result, StorageError};
use crate::repo::to_json;

/// Metadata for a stored receipt image (the compressed bytes stay in SQLite).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ReceiptImageInfo {
    pub id: Uuid,
    pub transaction_id: Uuid,
    pub mime: String,
    pub width: i64,
    pub height: i64,
    pub byte_size: i64,
}

#[derive(Clone, Debug)]
pub struct ReceiptImage {
    pub info: ReceiptImageInfo,
    pub data: Vec<u8>,
}

impl Db {
    /// Store one compressed receipt image for a live transaction in the ledger.
    pub fn create_receipt_image(
        &self,
        ledger_id: Uuid,
        transaction_id: Uuid,
        mime: &str,
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Result<ReceiptImageInfo> {
        self.store_receipt_image(ledger_id, transaction_id, mime, width, height, data, false)
    }

    /// Store a new compressed receipt image and soft-delete older images of the
    /// same transaction in the same database transaction, so a failed
    /// replacement never loses the existing photo.
    pub fn replace_receipt_image(
        &self,
        ledger_id: Uuid,
        transaction_id: Uuid,
        mime: &str,
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Result<ReceiptImageInfo> {
        self.store_receipt_image(ledger_id, transaction_id, mime, width, height, data, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn store_receipt_image(
        &self,
        ledger_id: Uuid,
        transaction_id: Uuid,
        mime: &str,
        width: u32,
        height: u32,
        data: &[u8],
        replace_previous: bool,
    ) -> Result<ReceiptImageInfo> {
        if data.is_empty() {
            return Err(StorageError::Other("ảnh hóa đơn rỗng".into()));
        }
        if width == 0 || height == 0 {
            return Err(StorageError::Other(
                "kích thước ảnh hóa đơn không hợp lệ".into(),
            ));
        }
        let txn_ledger: Option<String> = self
            .conn()
            .query_row(
                "SELECT ledger_id FROM transactions
                 WHERE id = ?1 AND deleted_at IS NULL",
                [transaction_id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        match txn_ledger {
            None => {
                return Err(StorageError::Other(format!(
                    "không thấy giao dịch {transaction_id}"
                )));
            }
            Some(found) if found != ledger_id.to_string() => {
                return Err(StorageError::Other(
                    "giao dịch không thuộc sổ hiện tại".into(),
                ));
            }
            Some(_) => {}
        }

        let info = ReceiptImageInfo {
            id: Uuid::now_v7(),
            transaction_id,
            mime: mime.to_string(),
            width: i64::from(width),
            height: i64::from(height),
            byte_size: data.len() as i64,
        };
        let hlc = self.next_hlc()?;
        let now = now_utc();
        let tx = self.conn().unchecked_transaction()?;
        if replace_previous {
            let previous: Vec<String> = {
                let mut stmt = tx.prepare(
                    "SELECT id FROM receipt_images
                     WHERE ledger_id = ?1 AND transaction_id = ?2 AND deleted_at IS NULL",
                )?;
                let rows = stmt.query_map(
                    rusqlite::params![ledger_id.to_string(), transaction_id.to_string()],
                    |row| row.get::<_, String>(0),
                )?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            };
            for raw in previous {
                tx.execute(
                    "UPDATE receipt_images
                     SET deleted_at = ?1, updated_at = ?1, device_id = ?2
                     WHERE id = ?3 AND deleted_at IS NULL",
                    rusqlite::params![now, self.device_id(), raw],
                )?;
                let old_id = Uuid::parse_str(&raw)
                    .map_err(|error| StorageError::Other(format!("receipt image id: {error}")))?;
                self.append_op(
                    &tx,
                    ledger_id,
                    &hlc,
                    "receipt_image",
                    old_id,
                    "delete",
                    &serde_json::json!({
                        "transaction_id": transaction_id,
                        "replaced_by": info.id,
                    }),
                )?;
            }
        }
        tx.execute(
            "INSERT INTO receipt_images
               (id, ledger_id, transaction_id, mime, width, height, byte_size, data,
                created_at, updated_at, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?10)",
            rusqlite::params![
                info.id.to_string(),
                ledger_id.to_string(),
                transaction_id.to_string(),
                info.mime,
                info.width,
                info.height,
                info.byte_size,
                data,
                now,
                self.device_id(),
            ],
        )?;
        // The op-log payload keeps metadata only; the blob stays in the row
        // (logical backups dump the table directly).
        self.append_op(
            &tx,
            ledger_id,
            &hlc,
            "receipt_image",
            info.id,
            "create",
            &to_json(&info)?,
        )?;
        tx.commit()?;
        Ok(info)
    }

    /// Soft-delete every live image of a transaction; returns how many rows
    /// were removed from the active set.
    pub fn delete_receipt_images(&self, ledger_id: Uuid, transaction_id: Uuid) -> Result<usize> {
        let ids: Vec<String> = {
            let mut stmt = self.conn().prepare(
                "SELECT id FROM receipt_images
                 WHERE ledger_id = ?1 AND transaction_id = ?2 AND deleted_at IS NULL",
            )?;
            let rows = stmt.query_map(
                rusqlite::params![ledger_id.to_string(), transaction_id.to_string()],
                |row| row.get::<_, String>(0),
            )?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        if ids.is_empty() {
            return Ok(0);
        }
        let hlc = self.next_hlc()?;
        let now = now_utc();
        let tx = self.conn().unchecked_transaction()?;
        for raw in &ids {
            tx.execute(
                "UPDATE receipt_images
                 SET deleted_at = ?1, updated_at = ?1, device_id = ?2
                 WHERE id = ?3 AND deleted_at IS NULL",
                rusqlite::params![now, self.device_id(), raw],
            )?;
            let image_id = Uuid::parse_str(raw)
                .map_err(|error| StorageError::Other(format!("receipt image id: {error}")))?;
            self.append_op(
                &tx,
                ledger_id,
                &hlc,
                "receipt_image",
                image_id,
                "delete",
                &serde_json::json!({ "transaction_id": transaction_id }),
            )?;
        }
        tx.commit()?;
        Ok(ids.len())
    }

    /// Latest live image for a transaction, if any.
    pub fn get_receipt_image(
        &self,
        ledger_id: Uuid,
        transaction_id: Uuid,
    ) -> Result<Option<ReceiptImage>> {
        let row = self
            .conn()
            .query_row(
                "SELECT id, transaction_id, mime, width, height, byte_size, data
                 FROM receipt_images
                 WHERE ledger_id = ?1 AND transaction_id = ?2 AND deleted_at IS NULL
                 ORDER BY created_at DESC, id DESC
                 LIMIT 1",
                rusqlite::params![ledger_id.to_string(), transaction_id.to_string()],
                |row| {
                    Ok(ReceiptImage {
                        info: ReceiptImageInfo {
                            id: crate::repo::get_uuid(row, "id")?,
                            transaction_id: crate::repo::get_uuid(row, "transaction_id")?,
                            mime: row.get("mime")?,
                            width: row.get("width")?,
                            height: row.get("height")?,
                            byte_size: row.get("byte_size")?,
                        },
                        data: row.get("data")?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    /// Transaction ids in the ledger that have at least one stored image.
    pub fn receipt_image_transaction_ids(&self, ledger_id: Uuid) -> Result<HashSet<Uuid>> {
        let mut stmt = self.conn().prepare(
            "SELECT DISTINCT transaction_id FROM receipt_images
             WHERE ledger_id = ?1 AND deleted_at IS NULL",
        )?;
        let rows = stmt.query_map([ledger_id.to_string()], |row| {
            crate::repo::get_uuid(row, "transaction_id")
        })?;
        let mut ids = HashSet::new();
        for row in rows {
            ids.insert(row?);
        }
        Ok(ids)
    }
}
