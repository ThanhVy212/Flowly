//! Monthly spending limits (`budgets`): a limit for one category (or the whole
//! ledger when `category_id` is `None`) effective from `start_date` onward.
//! A newer budget for the same category supersedes older ones from its start
//! month; progress is computed in `xu-analytics`.

use rusqlite::OptionalExtension;
use uuid::Uuid;
use xu_domain::money::Currency;
use xu_domain::timeutil::parse_date;

use crate::db::Db;
use crate::error::{Result, StorageError};
use crate::repo::to_json;

#[derive(Clone, Debug, serde::Serialize)]
pub struct Budget {
    pub id: Uuid,
    pub ledger_id: Uuid,
    pub category_id: Option<Uuid>,
    pub period: String,
    pub start_date: String,
    pub limit_minor: i64,
    pub currency: String,
    pub rollover: bool,
    /// `all` (default), `personal` or `business`.
    pub scope: String,
}

#[derive(Clone, Debug)]
pub struct NewBudget {
    pub category_id: Option<Uuid>,
    pub period: String,
    pub start_date: String,
    pub limit_minor: i64,
    pub currency: String,
    pub rollover: bool,
}

const BUDGET_COLS: &str =
    "id, ledger_id, category_id, period, start_date, limit_minor, currency, rollover, scope";

impl Db {
    pub fn create_budget(&self, ledger_id: Uuid, new: NewBudget) -> Result<Budget> {
        let currency = Currency::new(&new.currency)?.code().to_string();
        self.validate_budget(
            ledger_id,
            None,
            new.category_id,
            &new.period,
            &new.start_date,
            new.limit_minor,
            &currency,
        )?;
        let budget = Budget {
            id: Uuid::now_v7(),
            ledger_id,
            category_id: new.category_id,
            period: new.period,
            start_date: new.start_date,
            limit_minor: new.limit_minor,
            currency,
            rollover: new.rollover,
            scope: "all".to_string(),
        };
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "INSERT INTO budgets
               (id, ledger_id, category_id, period, start_date, limit_minor, currency,
                rollover, scope, created_at, updated_at, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10, ?11)",
            rusqlite::params![
                budget.id.to_string(),
                budget.ledger_id.to_string(),
                budget.category_id.map(|v| v.to_string()),
                budget.period,
                budget.start_date,
                budget.limit_minor,
                budget.currency,
                i64::from(budget.rollover),
                budget.scope,
                hlc.to_string(),
                self.device_id(),
            ],
        )?;
        self.append_op(
            &tx,
            ledger_id,
            &hlc,
            "budget",
            budget.id,
            "create",
            &to_json(&budget)?,
        )?;
        tx.commit()?;
        Ok(budget)
    }

    pub fn list_budgets(&self, ledger_id: Uuid) -> Result<Vec<Budget>> {
        let sql = format!(
            "SELECT {BUDGET_COLS} FROM budgets
             WHERE ledger_id = ?1 AND deleted_at IS NULL
             ORDER BY (category_id IS NOT NULL), start_date DESC, created_at DESC"
        );
        let mut stmt = self.conn().prepare(&sql)?;
        let rows = stmt.query_map([ledger_id.to_string()], map_budget)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn get_budget(&self, id: Uuid) -> Result<Option<Budget>> {
        let sql = format!("SELECT {BUDGET_COLS} FROM budgets WHERE id = ?1 AND deleted_at IS NULL");
        Ok(self
            .conn()
            .query_row(&sql, [id.to_string()], map_budget)
            .optional()?)
    }

    /// Replace the editable fields. `currency` and `period` stay as created so
    /// an edit cannot change what a budget measures.
    pub fn update_budget(
        &self,
        id: Uuid,
        category_id: Option<Uuid>,
        start_date: &str,
        limit_minor: i64,
    ) -> Result<Budget> {
        let existing = self
            .get_budget(id)?
            .ok_or_else(|| StorageError::NotFound(format!("budget {id}")))?;
        self.validate_budget(
            existing.ledger_id,
            Some(id),
            category_id,
            &existing.period,
            start_date,
            limit_minor,
            &existing.currency,
        )?;
        let updated = Budget {
            category_id,
            start_date: start_date.to_string(),
            limit_minor,
            ..existing
        };
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE budgets
             SET category_id = ?1, start_date = ?2, limit_minor = ?3,
                 updated_at = ?4, device_id = ?5
             WHERE id = ?6 AND deleted_at IS NULL",
            rusqlite::params![
                updated.category_id.map(|v| v.to_string()),
                updated.start_date,
                updated.limit_minor,
                hlc.to_string(),
                self.device_id(),
                id.to_string(),
            ],
        )?;
        self.append_op(
            &tx,
            updated.ledger_id,
            &hlc,
            "budget",
            id,
            "patch",
            &to_json(&updated)?,
        )?;
        tx.commit()?;
        Ok(updated)
    }

    pub fn delete_budget(&self, id: Uuid) -> Result<()> {
        let existing = self
            .get_budget(id)?
            .ok_or_else(|| StorageError::NotFound(format!("budget {id}")))?;
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE budgets SET deleted_at = ?1, updated_at = ?1, device_id = ?2
             WHERE id = ?3 AND deleted_at IS NULL",
            rusqlite::params![hlc.to_string(), self.device_id(), id.to_string()],
        )?;
        self.append_op(
            &tx,
            existing.ledger_id,
            &hlc,
            "budget",
            id,
            "delete",
            &serde_json::json!({}),
        )?;
        tx.commit()?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn validate_budget(
        &self,
        ledger_id: Uuid,
        ignore_id: Option<Uuid>,
        category_id: Option<Uuid>,
        period: &str,
        start_date: &str,
        limit_minor: i64,
        currency: &str,
    ) -> Result<()> {
        if !matches!(period, "weekly" | "monthly" | "yearly") {
            return Err(StorageError::Other(format!(
                "kỳ ngân sách không hợp lệ: {period}"
            )));
        }
        if currency != Currency::VND {
            return Err(StorageError::Other(
                "ngân sách hiện chỉ hỗ trợ tiền VND".into(),
            ));
        }
        if limit_minor <= 0 {
            return Err(StorageError::Other(
                "hạn mức ngân sách phải lớn hơn 0".into(),
            ));
        }
        let date = parse_date(start_date)?;
        if period == "monthly" && date.day() != 1 {
            return Err(StorageError::Other(
                "ngày bắt đầu ngân sách tháng phải là ngày 1 (YYYY-MM-01)".into(),
            ));
        }
        if let Some(category_id) = category_id {
            let kind: Option<String> = self
                .conn()
                .query_row(
                    "SELECT kind FROM categories
                     WHERE id = ?1 AND ledger_id = ?2 AND deleted_at IS NULL",
                    rusqlite::params![category_id.to_string(), ledger_id.to_string()],
                    |row| row.get(0),
                )
                .optional()?;
            match kind.as_deref() {
                None => {
                    return Err(StorageError::Other(
                        "danh mục ngân sách không tồn tại trong sổ này".into(),
                    ));
                }
                Some("expense") => {}
                Some(_) => {
                    return Err(StorageError::Other(
                        "chỉ đặt ngân sách cho danh mục chi tiêu".into(),
                    ));
                }
            }
        }
        let duplicate: bool = self.conn().query_row(
            "SELECT EXISTS(
               SELECT 1 FROM budgets
               WHERE ledger_id = ?1 AND category_id IS ?2 AND period = ?3
                 AND start_date = ?4 AND deleted_at IS NULL
                 AND (?5 IS NULL OR id <> ?5)
             )",
            rusqlite::params![
                ledger_id.to_string(),
                category_id.map(|v| v.to_string()),
                period,
                start_date,
                ignore_id.map(|v| v.to_string()),
            ],
            |row| row.get(0),
        )?;
        if duplicate {
            return Err(StorageError::Other(format!(
                "đã có ngân sách cho danh mục này kể từ {start_date}"
            )));
        }
        Ok(())
    }
}

fn map_budget(row: &rusqlite::Row<'_>) -> rusqlite::Result<Budget> {
    Ok(Budget {
        id: crate::repo::get_uuid(row, "id")?,
        ledger_id: crate::repo::get_uuid(row, "ledger_id")?,
        category_id: crate::repo::get_opt_uuid(row, "category_id")?,
        period: row.get("period")?,
        start_date: row.get("start_date")?,
        limit_minor: row.get("limit_minor")?,
        currency: row.get("currency")?,
        rollover: row.get::<_, i64>("rollover")? != 0,
        scope: row.get("scope")?,
    })
}
