use rusqlite::OptionalExtension;
use uuid::Uuid;
use xu_domain::timeutil::now_utc;

use crate::db::Db;
use crate::error::Result;
use crate::repo::to_json;

#[derive(Clone, Debug, serde::Serialize)]
pub struct Ledger {
    pub id: Uuid,
    pub name: String,
    pub base_currency: String,
    pub kind: String,
}

impl Db {
    pub fn create_ledger(&self, name: &str, base_currency: &str) -> Result<Ledger> {
        let id = Uuid::now_v7();
        let hlc = self.next_hlc()?;
        let ledger = Ledger {
            id,
            name: name.to_string(),
            base_currency: base_currency.to_ascii_uppercase(),
            kind: "personal".to_string(),
        };
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "INSERT INTO ledgers (id, name, base_currency, kind, created_at, updated_at, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            rusqlite::params![
                id.to_string(),
                ledger.name,
                ledger.base_currency,
                ledger.kind,
                now_utc(),
                hlc.to_string(),
                self.device_id(),
            ],
        )?;
        self.append_op(&tx, id, &hlc, "ledger", id, "create", &to_json(&ledger)?)?;
        tx.commit()?;
        Ok(ledger)
    }

    pub fn default_ledger(&self) -> Result<Option<Ledger>> {
        let id = crate::db::meta_get(self.conn(), "default_ledger_id")?;
        let Some(id) = id else {
            return Ok(None);
        };
        let id =
            Uuid::parse_str(&id).map_err(|e| crate::error::StorageError::Other(e.to_string()))?;
        self.get_ledger(id)
    }

    pub fn get_ledger(&self, id: Uuid) -> Result<Option<Ledger>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, name, base_currency, kind FROM ledgers WHERE id = ?1 AND deleted_at IS NULL",
                [id.to_string()],
                |row| {
                    Ok(Ledger {
                        id: crate::repo::get_uuid(row, "id")?,
                        name: row.get("name")?,
                        base_currency: row.get("base_currency")?,
                        kind: row.get("kind")?,
                    })
                },
            )
            .optional()?)
    }

    pub fn list_ledgers(&self) -> Result<Vec<Ledger>> {
        let mut stmt = self.conn().prepare(
            "SELECT id, name, base_currency, kind FROM ledgers
             WHERE deleted_at IS NULL ORDER BY created_at",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Ledger {
                id: crate::repo::get_uuid(row, "id")?,
                name: row.get("name")?,
                base_currency: row.get("base_currency")?,
                kind: row.get("kind")?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn set_default_ledger(&self, id: Uuid) -> Result<()> {
        crate::db::meta_set(self.conn(), "default_ledger_id", &id.to_string())
    }
}
