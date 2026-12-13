use rusqlite::OptionalExtension;
use uuid::Uuid;
use xu_domain::timeutil::now_utc;

use crate::db::Db;
use crate::error::{Result, StorageError};
use crate::repo::to_json;

#[derive(Clone, Debug, serde::Serialize)]
pub struct Category {
    pub id: Uuid,
    pub ledger_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub kind: String,
    pub sort_order: i64,
    pub icon: Option<String>,
    pub color: Option<String>,
}

impl Db {
    pub fn create_category(
        &self,
        ledger_id: Uuid,
        name: &str,
        kind: &str,
        parent_id: Option<Uuid>,
        sort_order: i64,
    ) -> Result<Category> {
        if kind != "income" && kind != "expense" {
            return Err(StorageError::Other(format!(
                "invalid category kind: {kind}"
            )));
        }
        let category = Category {
            id: Uuid::now_v7(),
            ledger_id,
            parent_id,
            name: name.to_string(),
            kind: kind.to_string(),
            sort_order,
            icon: None,
            color: None,
        };
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "INSERT INTO categories
               (id, ledger_id, parent_id, name, kind, sort_order, icon, color,
                created_at, updated_at, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            rusqlite::params![
                category.id.to_string(),
                category.ledger_id.to_string(),
                category.parent_id.map(|p| p.to_string()),
                category.name,
                category.kind,
                category.sort_order,
                category.icon,
                category.color,
                now_utc(),
                hlc.to_string(),
                self.device_id(),
            ],
        )?;
        self.append_op(
            &tx,
            ledger_id,
            &hlc,
            "category",
            category.id,
            "create",
            &to_json(&category)?,
        )?;
        tx.commit()?;
        Ok(category)
    }

    pub fn list_categories(&self, ledger_id: Uuid) -> Result<Vec<Category>> {
        let mut stmt = self.conn().prepare(
            "SELECT id, ledger_id, parent_id, name, kind, sort_order, icon, color
             FROM categories WHERE ledger_id = ?1 AND deleted_at IS NULL
             ORDER BY kind, sort_order, name",
        )?;
        let rows = stmt.query_map([ledger_id.to_string()], map_category)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn find_category(&self, ledger_id: Uuid, name: &str) -> Result<Option<Category>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, ledger_id, parent_id, name, kind, sort_order, icon, color
                 FROM categories
                 WHERE ledger_id = ?1 AND name = ?2 AND deleted_at IS NULL
                 LIMIT 1",
                rusqlite::params![ledger_id.to_string(), name],
                map_category,
            )
            .optional()?)
    }

    pub fn category_is_empty(&self, ledger_id: Uuid) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT NOT EXISTS(
               SELECT 1 FROM categories WHERE ledger_id = ?1 AND deleted_at IS NULL
             )",
            [ledger_id.to_string()],
            |row| row.get(0),
        )?)
    }
}

fn map_category(row: &rusqlite::Row<'_>) -> rusqlite::Result<Category> {
    Ok(Category {
        id: crate::repo::get_uuid(row, "id")?,
        ledger_id: crate::repo::get_uuid(row, "ledger_id")?,
        parent_id: crate::repo::get_opt_uuid(row, "parent_id")?,
        name: row.get("name")?,
        kind: row.get("kind")?,
        sort_order: row.get("sort_order")?,
        icon: row.get("icon")?,
        color: row.get("color")?,
    })
}
