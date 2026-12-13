//! Read-only aggregate queries over the ledger (plan-v3 §4.6).
//!
//! Everything here takes a `&rusqlite::Connection` so the CLI and the future
//! Tauri backend share exactly one set of numbers. Invariants encoded in SQL:
//! pending rows never count, merged duplicates never count twice, and transfers
//! never show up as income or expense.

use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum AnalyticsError {
    #[error("db error: {0}")]
    Sql(#[from] rusqlite::Error),

    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, AnalyticsError>;

#[derive(Clone, Debug, Serialize)]
pub struct AccountBalance {
    pub account_id: Uuid,
    pub name: String,
    pub currency: String,
    pub opening_minor: i64,
    pub balance_minor: i64,
    pub confirmed_transactions: i64,
    pub pending_transactions: i64,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct Cashflow {
    pub currency: String,
    pub income_minor: i64,
    pub expense_minor: i64,
    pub net_minor: i64,
    pub transaction_count: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CategoryTotal {
    pub category_id: Option<Uuid>,
    pub name: String,
    pub kind: String,
    pub total_minor: i64,
    pub transaction_count: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct MonthlyPoint {
    pub month: String,
    pub income_minor: i64,
    pub expense_minor: i64,
    pub net_minor: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CheckpointDrift {
    pub account_id: Uuid,
    pub name: String,
    pub as_of: String,
    pub checkpoint_minor: i64,
    pub computed_minor: i64,
    pub delta_minor: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CategorySuggestion {
    pub transaction_id: Uuid,
    pub category_id: Uuid,
    pub rule_name: String,
}

/// Balances per account: opening balance plus confirmed, non-merged, non-deleted
/// rows. Pending rows are counted separately so the UI can show "3 chờ duyệt".
pub fn account_balances(conn: &Connection, ledger_id: Uuid) -> Result<Vec<AccountBalance>> {
    let mut stmt = conn.prepare(
        "SELECT a.id, a.name, a.currency, a.opening_balance_minor,
                a.opening_balance_minor + COALESCE(SUM(
                  CASE WHEN t.status = 'confirmed' THEN t.amount_minor ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN t.status = 'confirmed' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN t.status = 'pending' THEN 1 ELSE 0 END), 0)
         FROM accounts a
         LEFT JOIN transactions t
           ON t.account_id = a.id AND t.deleted_at IS NULL AND t.merged_into_id IS NULL
         WHERE a.ledger_id = ?1 AND a.deleted_at IS NULL AND a.is_archived = 0
         GROUP BY a.id
         ORDER BY a.type, a.name",
    )?;
    let rows = stmt.query_map([ledger_id.to_string()], |row| {
        Ok(AccountBalance {
            account_id: parse_uuid(row.get::<_, String>(0)?)?,
            name: row.get(1)?,
            currency: row.get(2)?,
            opening_minor: row.get(3)?,
            balance_minor: row.get(4)?,
            confirmed_transactions: row.get(5)?,
            pending_transactions: row.get(6)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

/// Income/expense for a closed date range (`YYYY-MM-DD`, inclusive).
/// Transfers and merged duplicates are excluded.
pub fn cashflow(conn: &Connection, ledger_id: Uuid, from: &str, to: &str) -> Result<Cashflow> {
    let mut stmt = conn.prepare(
        "SELECT COALESCE(SUM(CASE WHEN amount_minor > 0 THEN amount_minor ELSE 0 END), 0),
                COALESCE(-SUM(CASE WHEN amount_minor < 0 THEN amount_minor ELSE 0 END), 0),
                COUNT(*)
         FROM transactions
         WHERE ledger_id = ?1 AND status = 'confirmed' AND deleted_at IS NULL
           AND merged_into_id IS NULL AND transfer_group_id IS NULL
           AND occurred_date BETWEEN ?2 AND ?3",
    )?;
    let (income, expense, count) =
        stmt.query_row(rusqlite::params![ledger_id.to_string(), from, to], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
    Ok(Cashflow {
        currency: base_currency(conn, ledger_id)?.unwrap_or_else(|| "VND".into()),
        income_minor: income,
        expense_minor: expense,
        net_minor: income - expense,
        transaction_count: count,
    })
}

/// Biggest spending categories first. `kind` is `expense`, `income` or `all`.
pub fn top_categories(
    conn: &Connection,
    ledger_id: Uuid,
    from: &str,
    to: &str,
    limit: u32,
) -> Result<Vec<CategoryTotal>> {
    let mut stmt = conn.prepare(
        "SELECT c.id, COALESCE(c.name, 'Chưa phân loại'), COALESCE(c.kind, 'expense'),
                SUM(ABS(t.amount_minor)), COUNT(*)
         FROM transactions t
         LEFT JOIN categories c ON c.id = t.category_id
         WHERE t.ledger_id = ?1 AND t.status = 'confirmed' AND t.deleted_at IS NULL
           AND t.merged_into_id IS NULL AND t.transfer_group_id IS NULL
           AND t.occurred_date BETWEEN ?2 AND ?3 AND t.amount_minor < 0
         GROUP BY c.id
         ORDER BY SUM(ABS(t.amount_minor)) DESC
         LIMIT ?4",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![ledger_id.to_string(), from, to, i64::from(limit)],
        |row| {
            Ok(CategoryTotal {
                category_id: parse_opt_uuid(row.get::<_, Option<String>>(0)?)?,
                name: row.get(1)?,
                kind: row.get(2)?,
                total_minor: row.get(3)?,
                transaction_count: row.get(4)?,
            })
        },
    )?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

/// One point per month, oldest first.
pub fn monthly_series(
    conn: &Connection,
    ledger_id: Uuid,
    from: &str,
    to: &str,
) -> Result<Vec<MonthlyPoint>> {
    let mut stmt = conn.prepare(
        "SELECT substr(occurred_date, 1, 7) AS month,
                COALESCE(SUM(CASE WHEN amount_minor > 0 THEN amount_minor ELSE 0 END), 0),
                COALESCE(-SUM(CASE WHEN amount_minor < 0 THEN amount_minor ELSE 0 END), 0)
         FROM transactions
         WHERE ledger_id = ?1 AND status = 'confirmed' AND deleted_at IS NULL
           AND merged_into_id IS NULL AND transfer_group_id IS NULL
           AND occurred_date BETWEEN ?2 AND ?3
         GROUP BY month
         ORDER BY month ASC",
    )?;
    let rows = stmt.query_map(rusqlite::params![ledger_id.to_string(), from, to], |row| {
        let income: i64 = row.get(1)?;
        let expense: i64 = row.get(2)?;
        Ok(MonthlyPoint {
            month: row.get(0)?,
            income_minor: income,
            expense_minor: expense,
            net_minor: income - expense,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

/// Compares the latest imported checkpoint with the computed balance. Non-zero
/// deltas mean a statement row is missing or doubled (plan-v3 §4.8).
pub fn checkpoint_drift(conn: &Connection, ledger_id: Uuid) -> Result<Vec<CheckpointDrift>> {
    let mut stmt = conn.prepare(
        "SELECT a.id, a.name, cp.as_of, cp.balance_minor,
                a.opening_balance_minor + COALESCE(SUM(
                  CASE WHEN t.status = 'confirmed' THEN t.amount_minor ELSE 0 END), 0)
         FROM accounts a
         JOIN (
           SELECT account_id, as_of, balance_minor,
                  ROW_NUMBER() OVER (
                    PARTITION BY account_id ORDER BY as_of DESC, created_at DESC
                  ) AS rn
           FROM balance_checkpoints WHERE deleted_at IS NULL
         ) cp ON cp.account_id = a.id AND cp.rn = 1
         LEFT JOIN transactions t
           ON t.account_id = a.id AND t.deleted_at IS NULL AND t.merged_into_id IS NULL
         WHERE a.ledger_id = ?1 AND a.deleted_at IS NULL
         GROUP BY a.id
         ORDER BY a.name",
    )?;
    let rows = stmt.query_map([ledger_id.to_string()], |row| {
        let checkpoint: i64 = row.get(3)?;
        let computed: i64 = row.get(4)?;
        Ok(CheckpointDrift {
            account_id: parse_uuid(row.get::<_, String>(0)?)?,
            name: row.get(1)?,
            as_of: row.get(2)?,
            checkpoint_minor: checkpoint,
            computed_minor: computed,
            delta_minor: computed - checkpoint,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

/// Rows still awaiting review, newest first; used by `xu pending`.
pub fn pending_summary(conn: &Connection, ledger_id: Uuid) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM transactions
         WHERE ledger_id = ?1 AND status = 'pending' AND deleted_at IS NULL",
        [ledger_id.to_string()],
        |row| row.get(0),
    )?)
}

/// Total per currency across all accounts (base currency first).
pub fn net_worth(conn: &Connection, ledger_id: Uuid) -> Result<Vec<(String, i64)>> {
    let balances = account_balances(conn, ledger_id)?;
    let mut totals: Vec<(String, i64)> = Vec::new();
    for balance in balances {
        match totals.iter_mut().find(|(c, _)| *c == balance.currency) {
            Some((_, total)) => *total += balance.balance_minor,
            None => totals.push((balance.currency.clone(), balance.balance_minor)),
        }
    }
    totals.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(totals)
}

fn base_currency(conn: &Connection, ledger_id: Uuid) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT base_currency FROM ledgers WHERE id = ?1",
            [ledger_id.to_string()],
            |row| row.get(0),
        )
        .optional()?)
}

fn parse_uuid(raw: String) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(&raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn parse_opt_uuid(raw: Option<String>) -> rusqlite::Result<Option<Uuid>> {
    raw.map(parse_uuid).transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use xu_domain::account::AccountType;
    use xu_domain::transaction::{Source, Status};
    use xu_storage::{NewAccount, NewTransaction};

    fn fixture() -> (xu_storage::Db, Uuid, Uuid) {
        let db = xu_storage::Db::open_in_memory(&xu_storage::generate_key_hex()).unwrap();
        let ledger = db.default_ledger().unwrap().unwrap();
        let account = db
            .create_account(
                ledger.id,
                NewAccount {
                    name: "MB".into(),
                    account_type: AccountType::Bank,
                    currency: "VND".into(),
                    opening_balance_minor: 1_000_000,
                    opening_date: "2026-12-01".into(),
                    institution: Some("MB".into()),
                    last4: Some("1234".into()),
                },
            )
            .unwrap();
        let food = db.find_category(ledger.id, "Ăn uống").unwrap().unwrap();
        let salary = db.find_category(ledger.id, "Lương").unwrap().unwrap();

        for (amount, category, day) in [
            (-45_000i64, Some(food.id), "2026-12-02"),
            (-100_000, Some(food.id), "2026-12-03"),
            (10_000_000, Some(salary.id), "2026-12-05"),
            (-55_000, None, "2026-11-30"),
        ] {
            let mut new = NewTransaction::new(account.id, amount)
                .occurred_date(day)
                .occurred_at(format!("{day}T08:00:00.000000Z"))
                .source(Source::Manual)
                .status(Status::Confirmed);
            if let Some(category) = category {
                new = new.category(category);
            }
            db.create_transaction(ledger.id, new).unwrap();
        }
        // Pending row must not affect balances or cashflow.
        db.create_transaction(
            ledger.id,
            NewTransaction::new(account.id, -999_000).occurred_date("2026-12-06"),
        )
        .unwrap();
        (db, ledger.id, account.id)
    }

    #[test]
    fn balance_ignores_pending() {
        let (db, ledger, account) = fixture();
        let balances = account_balances(db.conn(), ledger).unwrap();
        assert_eq!(balances.len(), 1);
        assert_eq!(
            balances[0].balance_minor,
            1_000_000 - 45_000 - 100_000 + 10_000_000 - 55_000
        );
        assert_eq!(balances[0].confirmed_transactions, 4);
        assert_eq!(balances[0].pending_transactions, 1);
        assert_eq!(
            db.account_balance(account).unwrap(),
            balances[0].balance_minor
        );
    }

    #[test]
    fn cashflow_excludes_pending_and_november() {
        let (db, ledger, _) = fixture();
        let flow = cashflow(db.conn(), ledger, "2026-12-01", "2026-12-31").unwrap();
        assert_eq!(flow.income_minor, 10_000_000);
        assert_eq!(flow.expense_minor, 145_000);
        assert_eq!(flow.net_minor, 9_855_000);
        assert_eq!(flow.transaction_count, 3);
    }

    #[test]
    fn top_categories_orders_by_spend() {
        let (db, ledger, _) = fixture();
        let top = top_categories(db.conn(), ledger, "2026-11-01", "2026-12-31", 5).unwrap();
        assert_eq!(top[0].name, "Ăn uống");
        assert_eq!(top[0].total_minor, 145_000);
        assert_eq!(top[1].name, "Chưa phân loại");
        assert_eq!(top[1].total_minor, 55_000);
    }

    #[test]
    fn monthly_series_is_grouped() {
        let (db, ledger, _) = fixture();
        let series = monthly_series(db.conn(), ledger, "2026-11-01", "2026-12-31").unwrap();
        assert_eq!(series.len(), 2);
        assert_eq!(series[0].month, "2026-11");
        assert_eq!(series[1].month, "2026-12");
        assert_eq!(series[1].net_minor, 9_855_000);
    }

    #[test]
    fn transfer_is_not_cashflow() {
        let (db, ledger, account) = fixture();
        let wallet = db
            .create_account(ledger, NewAccount::new("MoMo", AccountType::Ewallet, "VND"))
            .unwrap();
        let out = db
            .create_transaction(
                ledger,
                NewTransaction::new(account, -500_000)
                    .occurred_date("2026-12-10")
                    .status(Status::Confirmed),
            )
            .unwrap();
        let inn = db
            .create_transaction(
                ledger,
                NewTransaction::new(wallet.id, 500_000)
                    .occurred_date("2026-12-10")
                    .status(Status::Confirmed),
            )
            .unwrap();
        db.link_transfer(out.id, inn.id, true).unwrap();

        let flow = cashflow(db.conn(), ledger, "2026-12-01", "2026-12-31").unwrap();
        assert_eq!(flow.expense_minor, 145_000);
        assert_eq!(flow.income_minor, 10_000_000);
        let balances = account_balances(db.conn(), ledger).unwrap();
        assert_eq!(balances.len(), 2);
        assert_eq!(
            net_worth(db.conn(), ledger).unwrap(),
            vec![("VND".to_string(), 10_800_000)]
        );
    }

    #[test]
    fn checkpoint_drift_reports_delta() {
        let (db, ledger, account) = fixture();
        db.insert_checkpoint(
            ledger,
            xu_storage::NewCheckpoint {
                account_id: account,
                as_of: "2026-12-06".into(),
                balance_minor: 10_800_000,
                currency: "VND".into(),
                source: "statement".into(),
                import_batch_id: None,
            },
        )
        .unwrap();
        let drift = checkpoint_drift(db.conn(), ledger).unwrap();
        assert_eq!(drift.len(), 1);
        assert_eq!(drift[0].delta_minor, 0);

        db.insert_checkpoint(
            ledger,
            xu_storage::NewCheckpoint {
                account_id: account,
                as_of: "2026-12-07".into(),
                balance_minor: 10_000_000,
                currency: "VND".into(),
                source: "statement".into(),
                import_batch_id: None,
            },
        )
        .unwrap();
        let drift = checkpoint_drift(db.conn(), ledger).unwrap();
        assert_eq!(drift[0].delta_minor, 800_000);
    }
}
