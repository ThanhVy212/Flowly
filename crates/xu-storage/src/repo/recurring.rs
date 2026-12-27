//! Recurring transactions (`recurring`): templates that create a *pending*
//! transaction each time they fall due, so the user still approves every
//! generated entry. Supports simple iCalendar-like rules:
//! `FREQ=DAILY|WEEKLY|MONTHLY|YEARLY;INTERVAL=n`.
//!
//! `next_due` is always the next occurrence that has not been generated yet.

use rusqlite::OptionalExtension;
use time::{Date, Duration, Month};
use uuid::Uuid;
use xu_domain::money::Currency;
use xu_domain::timeutil::{date_to_string, parse_date};
use xu_domain::transaction::{Source, Status, Transaction};

use crate::db::Db;
use crate::error::{Result, StorageError};
use crate::repo::to_json;
use crate::repo::transaction::NewTransaction;

#[derive(Clone, Debug, serde::Serialize)]
pub struct Recurring {
    pub id: Uuid,
    pub ledger_id: Uuid,
    pub name: String,
    pub account_id: Uuid,
    pub category_id: Option<Uuid>,
    /// Negative = expense, positive = income.
    pub amount_minor: i64,
    pub currency: String,
    pub rrule: String,
    pub next_due: String,
    pub status: String,
}

#[derive(Clone, Debug)]
pub struct NewRecurring {
    pub name: String,
    pub account_id: Uuid,
    pub category_id: Option<Uuid>,
    pub amount_minor: i64,
    pub rrule: String,
    pub next_due: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

const RECURRING_COLS: &str =
    "id, ledger_id, name, account_id, category_id, amount_minor, currency, rrule, next_due, status";

/// Parses `FREQ=...;INTERVAL=n` into `(frequency, interval)`.
fn parse_rrule(rrule: &str) -> Result<(Freq, i64)> {
    let mut freq: Option<Freq> = None;
    let mut interval: i64 = 1;
    let mut parts = 0;
    for token in rrule.split(';').map(str::trim).filter(|t| !t.is_empty()) {
        parts += 1;
        let Some((key, value)) = token.split_once('=') else {
            return Err(StorageError::Other(format!(
                "quy tắc định kỳ không hợp lệ: {token}"
            )));
        };
        match key.trim().to_ascii_uppercase().as_str() {
            "FREQ" => {
                freq = Some(match value.trim().to_ascii_uppercase().as_str() {
                    "DAILY" => Freq::Daily,
                    "WEEKLY" => Freq::Weekly,
                    "MONTHLY" => Freq::Monthly,
                    "YEARLY" => Freq::Yearly,
                    other => {
                        return Err(StorageError::Other(format!(
                            "tần suất định kỳ không hợp lệ: {other}"
                        )));
                    }
                });
            }
            "INTERVAL" => {
                let parsed: i64 = value.trim().parse().map_err(|_| {
                    StorageError::Other(format!("khoảng cách định kỳ không hợp lệ: {value}"))
                })?;
                if !(1..=365).contains(&parsed) {
                    return Err(StorageError::Other(
                        "khoảng cách định kỳ phải từ 1 đến 365".into(),
                    ));
                }
                interval = parsed;
            }
            other => {
                return Err(StorageError::Other(format!(
                    "thành phần quy tắc định kỳ không hỗ trợ: {other}"
                )));
            }
        }
    }
    let freq = freq.ok_or_else(|| StorageError::Other("quy tắc định kỳ thiếu FREQ".into()))?;
    if parts == 0 {
        return Err(StorageError::Other("quy tắc định kỳ rỗng".into()));
    }
    Ok((freq, interval))
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 30,
    }
}

fn make_date(year: i32, month: u8, day: u8) -> Result<Date> {
    let month = Month::try_from(month)
        .map_err(|_| StorageError::Other(format!("tháng không hợp lệ: {month}")))?;
    Date::from_calendar_date(year, month, day)
        .map_err(|error| StorageError::Other(format!("ngày không hợp lệ: {error}")))
}

fn advance_date(date: Date, freq: Freq, interval: i64) -> Result<Date> {
    match freq {
        Freq::Daily => Ok(date + Duration::days(interval)),
        Freq::Weekly => Ok(date + Duration::days(7 * interval)),
        Freq::Monthly => {
            let total =
                i64::from(date.year()) * 12 + i64::from(u8::from(date.month())) - 1 + interval;
            let year = i32::try_from(total.div_euclid(12))
                .map_err(|_| StorageError::Other("năm vượt giới hạn".into()))?;
            let month = (total.rem_euclid(12) + 1) as u8;
            let day = date.day().min(days_in_month(year, month));
            make_date(year, month, day)
        }
        Freq::Yearly => {
            let year = date.year()
                + i32::try_from(interval)
                    .map_err(|_| StorageError::Other("năm vượt giới hạn".into()))?;
            let month = u8::from(date.month());
            let day = date.day().min(days_in_month(year, month));
            make_date(year, month, day)
        }
    }
}

/// Next occurrence after `after` as `(YYYY-MM-DD)`.
#[cfg(test)]
pub fn next_recurrence_date(rrule: &str, after: &str) -> Result<String> {
    let (freq, interval) = parse_rrule(rrule)?;
    let date = parse_date(after)?;
    Ok(date_to_string(advance_date(date, freq, interval)?))
}

/// Next occurrence as a `Date` (used for forecasts).
pub fn next_recurrence(after: Date, rrule: &str) -> Result<Date> {
    let (freq, interval) = parse_rrule(rrule)?;
    advance_date(after, freq, interval)
}

impl Db {
    pub fn create_recurring(&self, ledger_id: Uuid, new: NewRecurring) -> Result<Recurring> {
        let (currency, category_id, next_due) = self.validate_recurring(
            ledger_id,
            Some(new.account_id),
            new.category_id,
            &new.rrule,
            &new.next_due,
        )?;
        let name = new.name.trim().to_string();
        if name.is_empty() {
            return Err(StorageError::Other(
                "tên giao dịch định kỳ không được rỗng".into(),
            ));
        }
        if new.amount_minor == 0 {
            return Err(StorageError::Other("số tiền định kỳ phải khác 0".into()));
        }
        let recurring = Recurring {
            id: Uuid::now_v7(),
            ledger_id,
            name,
            account_id: new.account_id,
            category_id,
            amount_minor: new.amount_minor,
            currency,
            rrule: new.rrule.trim().to_ascii_uppercase(),
            next_due,
            status: "active".to_string(),
        };
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "INSERT INTO recurring
               (id, ledger_id, name, account_id, category_id, amount_minor, currency,
                rrule, next_due, status, created_at, updated_at, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'active', ?10, ?10, ?11)",
            rusqlite::params![
                recurring.id.to_string(),
                recurring.ledger_id.to_string(),
                recurring.name,
                recurring.account_id.to_string(),
                recurring.category_id.map(|v| v.to_string()),
                recurring.amount_minor,
                recurring.currency,
                recurring.rrule,
                recurring.next_due,
                hlc.to_string(),
                self.device_id(),
            ],
        )?;
        self.append_op(
            &tx,
            ledger_id,
            &hlc,
            "recurring",
            recurring.id,
            "create",
            &to_json(&recurring)?,
        )?;
        tx.commit()?;
        Ok(recurring)
    }

    pub fn list_recurring(&self, ledger_id: Uuid) -> Result<Vec<Recurring>> {
        let sql = format!(
            "SELECT {RECURRING_COLS} FROM recurring
             WHERE ledger_id = ?1 AND deleted_at IS NULL
             ORDER BY (status = 'active') DESC, next_due, name"
        );
        let mut stmt = self.conn().prepare(&sql)?;
        let rows = stmt.query_map([ledger_id.to_string()], map_recurring)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn get_recurring(&self, id: Uuid) -> Result<Option<Recurring>> {
        let sql =
            format!("SELECT {RECURRING_COLS} FROM recurring WHERE id = ?1 AND deleted_at IS NULL");
        Ok(self
            .conn()
            .query_row(&sql, [id.to_string()], map_recurring)
            .optional()?)
    }

    pub fn update_recurring(
        &self,
        id: Uuid,
        name: &str,
        account_id: Uuid,
        category_id: Option<Uuid>,
        amount_minor: i64,
        rrule: &str,
        next_due: &str,
    ) -> Result<Recurring> {
        let existing = self
            .get_recurring(id)?
            .ok_or_else(|| StorageError::NotFound(format!("recurring {id}")))?;
        let name = name.trim();
        if name.is_empty() {
            return Err(StorageError::Other(
                "tên giao dịch định kỳ không được rỗng".into(),
            ));
        }
        if amount_minor == 0 {
            return Err(StorageError::Other("số tiền định kỳ phải khác 0".into()));
        }
        let (currency, category_id, next_due) = self.validate_recurring(
            existing.ledger_id,
            Some(account_id),
            category_id,
            rrule,
            next_due,
        )?;
        let updated = Recurring {
            name: name.to_string(),
            account_id,
            category_id,
            amount_minor,
            currency,
            rrule: rrule.trim().to_ascii_uppercase(),
            next_due,
            ..existing
        };
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE recurring
             SET name = ?1, account_id = ?2, category_id = ?3, amount_minor = ?4,
                 currency = ?5, rrule = ?6, next_due = ?7, updated_at = ?8, device_id = ?9
             WHERE id = ?10 AND deleted_at IS NULL",
            rusqlite::params![
                updated.name,
                updated.account_id.to_string(),
                updated.category_id.map(|v| v.to_string()),
                updated.amount_minor,
                updated.currency,
                updated.rrule,
                updated.next_due,
                hlc.to_string(),
                self.device_id(),
                id.to_string(),
            ],
        )?;
        self.append_op(
            &tx,
            updated.ledger_id,
            &hlc,
            "recurring",
            id,
            "patch",
            &to_json(&updated)?,
        )?;
        tx.commit()?;
        Ok(updated)
    }

    pub fn set_recurring_status(&self, id: Uuid, status: &str) -> Result<()> {
        if !matches!(status, "active" | "paused" | "ended") {
            return Err(StorageError::Other(format!(
                "trạng thái định kỳ không hợp lệ: {status}"
            )));
        }
        let existing = self
            .get_recurring(id)?
            .ok_or_else(|| StorageError::NotFound(format!("recurring {id}")))?;
        if existing.status == status {
            return Ok(());
        }
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE recurring SET status = ?1, updated_at = ?2, device_id = ?3
             WHERE id = ?4 AND deleted_at IS NULL",
            rusqlite::params![status, hlc.to_string(), self.device_id(), id.to_string(),],
        )?;
        self.append_op(
            &tx,
            existing.ledger_id,
            &hlc,
            "recurring",
            id,
            "patch",
            &serde_json::json!({ "status": status }),
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_recurring(&self, id: Uuid) -> Result<()> {
        let existing = self
            .get_recurring(id)?
            .ok_or_else(|| StorageError::NotFound(format!("recurring {id}")))?;
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE recurring SET deleted_at = ?1, updated_at = ?1, device_id = ?2
             WHERE id = ?3 AND deleted_at IS NULL",
            rusqlite::params![hlc.to_string(), self.device_id(), id.to_string()],
        )?;
        self.append_op(
            &tx,
            existing.ledger_id,
            &hlc,
            "recurring",
            id,
            "delete",
            &serde_json::json!({}),
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Generate pending transactions for every active recurring rule whose
    /// `next_due <= today`, advancing `next_due` past today. Capped at 24
    /// occurrences per rule per call so a long-overdue rule cannot flood the
    /// ledger in one click; calling again continues where it stopped.
    pub fn post_due_recurring(&self, ledger_id: Uuid, today: &str) -> Result<Vec<Transaction>> {
        let today = date_to_string(parse_date(today)?);
        let rules = self.list_recurring(ledger_id)?;
        let mut created = Vec::new();
        for rule in rules {
            if rule.status != "active" || rule.next_due > today {
                continue;
            }
            let mut due = parse_date(&rule.next_due)?;
            let end = parse_date(&today)?;
            let mut generated = 0;
            while due <= end && generated < 24 {
                let due_str = date_to_string(due);
                let mut new = NewTransaction::new(rule.account_id, rule.amount_minor)
                    .currency(rule.currency.clone())
                    .occurred_date(due_str.clone())
                    .occurred_at(format!("{due_str}T00:00:00.000000Z"))
                    .note(rule.name.clone())
                    .source(Source::Manual)
                    .status(Status::Pending);
                if let Some(category_id) = rule.category_id {
                    new = new.category(category_id);
                }
                let txn = self.create_transaction(ledger_id, new)?;
                created.push(txn);
                generated += 1;
                due = next_recurrence(due, &rule.rrule)?;
            }
            let next_due = date_to_string(due);
            if next_due != rule.next_due {
                let hlc = self.next_hlc()?;
                let tx = self.conn().unchecked_transaction()?;
                tx.execute(
                    "UPDATE recurring SET next_due = ?1, updated_at = ?2, device_id = ?3
                     WHERE id = ?4 AND deleted_at IS NULL",
                    rusqlite::params![
                        next_due,
                        hlc.to_string(),
                        self.device_id(),
                        rule.id.to_string(),
                    ],
                )?;
                self.append_op(
                    &tx,
                    ledger_id,
                    &hlc,
                    "recurring",
                    rule.id,
                    "patch",
                    &serde_json::json!({ "next_due": next_due }),
                )?;
                tx.commit()?;
            }
        }
        Ok(created)
    }

    /// Number of active recurring rules that are due on or before `today`.
    pub fn recurring_due_count(&self, ledger_id: Uuid, today: &str) -> Result<i64> {
        let today = date_to_string(parse_date(today)?);
        Ok(self.conn().query_row(
            "SELECT count(*) FROM recurring
             WHERE ledger_id = ?1 AND deleted_at IS NULL
               AND status = 'active' AND next_due <= ?2",
            rusqlite::params![ledger_id.to_string(), today],
            |row| row.get(0),
        )?)
    }

    /// Total *expense* amount (positive VND) of active recurring rules whose
    /// upcoming occurrences fall inside `[from, to]`, using each rule's
    /// `next_due` as the first not-yet-generated occurrence.
    pub fn recurring_forecast_minor(&self, ledger_id: Uuid, from: &str, to: &str) -> Result<i64> {
        let start = parse_date(from)?;
        let end = parse_date(to)?;
        let mut total: i64 = 0;
        for rule in self.list_recurring(ledger_id)? {
            if rule.status != "active" || rule.amount_minor >= 0 || rule.currency != Currency::VND {
                continue;
            }
            let mut due = parse_date(&rule.next_due)?;
            let mut guard = 0;
            while due < start && guard < 600 {
                due = next_recurrence(due, &rule.rrule)?;
                guard += 1;
            }
            while due <= end && guard < 600 {
                total = total.saturating_add(rule.amount_minor.abs());
                due = next_recurrence(due, &rule.rrule)?;
                guard += 1;
            }
        }
        Ok(total)
    }

    fn validate_recurring(
        &self,
        ledger_id: Uuid,
        account_id: Option<Uuid>,
        category_id: Option<Uuid>,
        rrule: &str,
        next_due: &str,
    ) -> Result<(String, Option<Uuid>, String)> {
        parse_rrule(rrule)?;
        let next_due = date_to_string(parse_date(next_due)?);
        let account = match account_id {
            Some(account_id) => self
                .get_account(account_id)?
                .filter(|account| account.ledger_id == ledger_id && account.deleted_at.is_none())
                .ok_or_else(|| {
                    StorageError::Other("tài khoản định kỳ không tồn tại trong sổ này".into())
                })?,
            None => return Err(StorageError::Other("thiếu tài khoản định kỳ".into())),
        };
        if account.is_archived {
            return Err(StorageError::Other(format!(
                "tài khoản {} đã lưu trữ",
                account.name
            )));
        }
        if account.currency != Currency::VND {
            return Err(StorageError::Other(
                "giao dịch định kỳ hiện chỉ hỗ trợ tài khoản VND".into(),
            ));
        }
        if let Some(category_id) = category_id {
            let exists: bool = self.conn().query_row(
                "SELECT EXISTS(SELECT 1 FROM categories
                               WHERE id = ?1 AND ledger_id = ?2 AND deleted_at IS NULL)",
                rusqlite::params![category_id.to_string(), ledger_id.to_string()],
                |row| row.get(0),
            )?;
            if !exists {
                return Err(StorageError::Other(
                    "danh mục định kỳ không tồn tại trong sổ này".into(),
                ));
            }
        }
        Ok((account.currency, category_id, next_due))
    }
}

fn map_recurring(row: &rusqlite::Row<'_>) -> rusqlite::Result<Recurring> {
    Ok(Recurring {
        id: crate::repo::get_uuid(row, "id")?,
        ledger_id: crate::repo::get_uuid(row, "ledger_id")?,
        name: row.get("name")?,
        account_id: crate::repo::get_uuid(row, "account_id")?,
        category_id: crate::repo::get_opt_uuid(row, "category_id")?,
        amount_minor: row.get("amount_minor")?,
        currency: row.get("currency")?,
        rrule: row.get("rrule")?,
        next_due: row.get("next_due")?,
        status: row.get("status")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rrule_advances_calendar_periods() {
        assert_eq!(
            next_recurrence_date("FREQ=DAILY", "2026-12-31").unwrap(),
            "2027-01-01"
        );
        assert_eq!(
            next_recurrence_date("FREQ=WEEKLY", "2026-12-26").unwrap(),
            "2027-01-02"
        );
        assert_eq!(
            next_recurrence_date("FREQ=WEEKLY;INTERVAL=2", "2026-12-26").unwrap(),
            "2027-01-09"
        );
        // Month-end clamps (2026 is not a leap year).
        assert_eq!(
            next_recurrence_date("FREQ=MONTHLY", "2026-01-31").unwrap(),
            "2026-02-28"
        );
        assert_eq!(
            next_recurrence_date("FREQ=MONTHLY;INTERVAL=12", "2024-02-29").unwrap(),
            "2025-02-28"
        );
        assert_eq!(
            next_recurrence_date("FREQ=YEARLY", "2026-12-26").unwrap(),
            "2027-12-26"
        );
        assert_eq!(
            next_recurrence_date("FREQ=MONTHLY", "2026-12-15").unwrap(),
            "2027-01-15"
        );
    }

    #[test]
    fn invalid_rules_are_rejected() {
        assert!(next_recurrence_date("", "2026-12-26").is_err());
        assert!(next_recurrence_date("FREQ=HOURLY", "2026-12-26").is_err());
        assert!(next_recurrence_date("FREQ=MONTHLY;INTERVAL=0", "2026-12-26").is_err());
        assert!(next_recurrence_date("FREQ=MONTHLY;BYDAY=MO", "2026-12-26").is_err());
        assert!(next_recurrence_date("INTERVAL=2", "2026-12-26").is_err());
    }
}
