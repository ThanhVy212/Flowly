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
    /// `personal`, `business` or `None` (shared by both).
    pub scope: Option<String>,
    pub sort_order: i64,
    pub icon: Option<String>,
    pub color: Option<String>,
    /// Hidden categories stay in history/reports but are skipped by pickers.
    pub is_hidden: bool,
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
        self.create_category_scoped(ledger_id, name, kind, parent_id, sort_order, None)
    }

    pub fn create_category_scoped(
        &self,
        ledger_id: Uuid,
        name: &str,
        kind: &str,
        parent_id: Option<Uuid>,
        sort_order: i64,
        scope: Option<&str>,
    ) -> Result<Category> {
        if kind != "income" && kind != "expense" {
            return Err(StorageError::Other(format!(
                "invalid category kind: {kind}"
            )));
        }
        if let Some(scope) = scope {
            if scope != "personal" && scope != "business" {
                return Err(StorageError::Other(format!(
                    "invalid category scope: {scope}"
                )));
            }
        }
        let name = name.trim();
        if name.is_empty() {
            return Err(StorageError::Other("tên danh mục không được rỗng".into()));
        }
        if let Some(parent_id) = parent_id {
            let parent = self
                .get_category(parent_id)?
                .filter(|parent| parent.ledger_id == ledger_id)
                .ok_or_else(|| {
                    StorageError::Other("danh mục cha không tồn tại trong sổ này".into())
                })?;
            if parent.parent_id.is_some() {
                return Err(StorageError::Other(
                    "chỉ hỗ trợ 2 cấp danh mục (cha → con)".into(),
                ));
            }
            if parent.kind != kind {
                return Err(StorageError::Other(
                    "danh mục cha phải cùng loại thu/chi".into(),
                ));
            }
        }
        let category = Category {
            id: Uuid::now_v7(),
            ledger_id,
            parent_id,
            name: name.to_string(),
            kind: kind.to_string(),
            scope: scope.map(str::to_string),
            sort_order,
            icon: None,
            color: None,
            is_hidden: false,
        };
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "INSERT INTO categories
               (id, ledger_id, parent_id, name, kind, scope, sort_order, icon, color,
                created_at, updated_at, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            rusqlite::params![
                category.id.to_string(),
                category.ledger_id.to_string(),
                category.parent_id.map(|p| p.to_string()),
                category.name,
                category.kind,
                category.scope,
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
            "SELECT id, ledger_id, parent_id, name, kind, scope, sort_order, icon, color,
                    is_hidden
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
                "SELECT id, ledger_id, parent_id, name, kind, scope, sort_order, icon, color,
                        is_hidden
                 FROM categories
                 WHERE ledger_id = ?1 AND name = ?2 AND deleted_at IS NULL
                 LIMIT 1",
                rusqlite::params![ledger_id.to_string(), name],
                map_category,
            )
            .optional()?)
    }

    /// Rename / re-scope / re-parent a category. Logs a full `patch`.
    pub fn update_category(
        &self,
        id: Uuid,
        name: &str,
        kind: &str,
        parent_id: Option<Uuid>,
        scope: Option<&str>,
    ) -> Result<Category> {
        let existing = self
            .get_category(id)?
            .ok_or_else(|| StorageError::NotFound(format!("category {id}")))?;
        let name = name.trim();
        if name.is_empty() {
            return Err(StorageError::Other("tên danh mục không được rỗng".into()));
        }
        if kind != "income" && kind != "expense" {
            return Err(StorageError::Other(format!(
                "invalid category kind: {kind}"
            )));
        }
        if let Some(scope) = scope {
            if scope != "personal" && scope != "business" {
                return Err(StorageError::Other(format!(
                    "invalid category scope: {scope}"
                )));
            }
        }
        if let Some(parent_id) = parent_id {
            if parent_id == id {
                return Err(StorageError::Other(
                    "danh mục không thể là cha của chính nó".into(),
                ));
            }
            let parent = self
                .get_category(parent_id)?
                .filter(|parent| parent.ledger_id == existing.ledger_id)
                .ok_or_else(|| StorageError::Other("danh mục cha không tồn tại".into()))?;
            if parent.parent_id.is_some() {
                return Err(StorageError::Other(
                    "chỉ hỗ trợ 2 cấp danh mục (cha → con)".into(),
                ));
            }
            if parent.kind != kind {
                return Err(StorageError::Other(
                    "danh mục cha phải cùng loại thu/chi".into(),
                ));
            }
        }
        let updated = Category {
            name: name.to_string(),
            kind: kind.to_string(),
            parent_id,
            scope: scope.map(str::to_string),
            ..existing
        };
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE categories
             SET name = ?1, kind = ?2, parent_id = ?3, scope = ?4, updated_at = ?5, device_id = ?6
             WHERE id = ?7 AND deleted_at IS NULL",
            rusqlite::params![
                updated.name,
                updated.kind,
                updated.parent_id.map(|p| p.to_string()),
                updated.scope,
                hlc.to_string(),
                self.device_id(),
                id.to_string(),
            ],
        )?;
        self.append_op(
            &tx,
            updated.ledger_id,
            &hlc,
            "category",
            updated.id,
            "patch",
            &to_json(&updated)?,
        )?;
        tx.commit()?;
        Ok(updated)
    }

    /// Soft-delete a category that is not referenced by any transaction,
    /// budget, recurring rule or child category (history never loses names).
    pub fn delete_category(&self, id: Uuid) -> Result<()> {
        let category = self
            .get_category(id)?
            .ok_or_else(|| StorageError::NotFound(format!("category {id}")))?;
        let count = |sql: &str| -> Result<i64> {
            Ok(self
                .conn()
                .query_row(sql, [id.to_string()], |row| row.get(0))?)
        };
        let txns = count(
            "SELECT count(*) FROM transactions WHERE category_id = ?1 AND deleted_at IS NULL",
        )?;
        let children =
            count("SELECT count(*) FROM categories WHERE parent_id = ?1 AND deleted_at IS NULL")?;
        let budgets =
            count("SELECT count(*) FROM budgets WHERE category_id = ?1 AND deleted_at IS NULL")?;
        let recurring =
            count("SELECT count(*) FROM recurring WHERE category_id = ?1 AND deleted_at IS NULL")?;
        let rules =
            count("SELECT count(*) FROM rules WHERE category_id = ?1 AND deleted_at IS NULL")?;
        let mut reasons = Vec::new();
        if children > 0 {
            reasons.push(format!("{children} danh mục con"));
        }
        if txns > 0 {
            reasons.push(format!("{txns} giao dịch"));
        }
        if budgets > 0 {
            reasons.push(format!("{budgets} ngân sách"));
        }
        if recurring > 0 {
            reasons.push(format!("{recurring} giao dịch định kỳ"));
        }
        if rules > 0 {
            reasons.push(format!("{rules} luật phân loại"));
        }
        if !reasons.is_empty() {
            return Err(StorageError::Other(format!(
                "không xoá được danh mục {}: còn {}",
                category.name,
                reasons.join(", ")
            )));
        }
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE categories SET deleted_at = ?1, updated_at = ?1, device_id = ?2
             WHERE id = ?3 AND deleted_at IS NULL",
            rusqlite::params![hlc.to_string(), self.device_id(), id.to_string()],
        )?;
        self.append_op(
            &tx,
            category.ledger_id,
            &hlc,
            "category",
            id,
            "delete",
            &serde_json::json!({}),
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_category(&self, id: Uuid) -> Result<Option<Category>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, ledger_id, parent_id, name, kind, scope, sort_order, icon, color,
                        is_hidden
                 FROM categories WHERE id = ?1 AND deleted_at IS NULL",
                [id.to_string()],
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
        scope: row.get("scope")?,
        sort_order: row.get("sort_order")?,
        icon: row.get("icon")?,
        color: row.get("color")?,
        is_hidden: row.get::<_, i64>("is_hidden")? != 0,
    })
}
