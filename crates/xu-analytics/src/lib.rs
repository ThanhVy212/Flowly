//! Read-only aggregate queries over the ledger (plan-v3 §4.6).
//!
//! Everything here takes a `&rusqlite::Connection` so the CLI and the future
//! Tauri backend share exactly one set of numbers. Invariants encoded in SQL:
//! pending rows never count, merged duplicates never count twice, and transfers
//! never show up as income or expense.

use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use uuid::Uuid;
use xu_domain::transaction::TransactionDetails;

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

/// A pending row dated on/before the checkpoint date: approving it would
/// change the computed balance, so it is the first suspect when drift != 0.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct DriftPendingRow {
    pub id: Uuid,
    pub occurred_date: String,
    pub note: Option<String>,
    pub amount_minor: i64,
}

/// Break in the running-balance chain of imported statement rows (rows with
/// `balance_after_minor`). `missing_minor` is the net amount that must sit
/// between the two dates for the statement's own balances to add up; its sign
/// matches a transaction that is absent (negative = missing expense).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct StatementChainGap {
    pub from_date: String,
    pub to_date: String,
    pub from_balance_minor: i64,
    pub to_balance_minor: i64,
    pub missing_minor: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CheckpointDrift {
    pub account_id: Uuid,
    pub name: String,
    pub currency: String,
    pub as_of: String,
    pub checkpoint_minor: i64,
    pub computed_minor: i64,
    pub delta_minor: i64,
    pub pending_rows: Vec<DriftPendingRow>,
    pub pending_sum_minor: i64,
    pub gaps: Vec<StatementChainGap>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CategorySuggestion {
    pub transaction_id: Uuid,
    pub category_id: Uuid,
    pub rule_name: String,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct ScopeSplit {
    pub currency: String,
    pub personal_income_minor: i64,
    pub personal_expense_minor: i64,
    pub business_income_minor: i64,
    pub business_expense_minor: i64,
    pub unclassified_expense_minor: i64,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct MonthlyScopePoint {
    pub month: String,
    pub personal_expense_minor: i64,
    pub business_expense_minor: i64,
    pub unclassified_expense_minor: i64,
    pub income_minor: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct BusinessExpenseRow {
    pub id: Uuid,
    pub occurred_date: String,
    pub note: Option<String>,
    /// Structured details logged from receipts / notifications / statements.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<TransactionDetails>,
    pub category_name: Option<String>,
    pub account_name: String,
    pub business_party: Option<String>,
    pub invoice_number: Option<String>,
    /// VAT in the transaction's original currency.
    pub vat_minor: i64,
    /// VAT converted to VND using the transaction's FX snapshot.
    pub vat_base_minor: i64,
    pub currency: String,
    /// Signed amount in the original currency (negative = money out).
    pub amount_minor: i64,
    /// Signed amount converted to VND using the transaction's FX snapshot.
    pub base_amount_minor: i64,
    pub fx_rate_num: Option<i64>,
    pub fx_rate_den: Option<i64>,
    pub reimbursable: bool,
    pub reported_at: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BusinessReport {
    pub currency: String,
    pub from: String,
    pub to: String,
    pub rows: Vec<BusinessExpenseRow>,
    pub row_count: i64,
    pub total_minor: i64,
    pub vat_minor: i64,
    pub reimbursable_minor: i64,
    pub reported_count: i64,
}

/// Week (Monday–Sunday) or calendar month.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FlowPeriodKind {
    Week,
    Month,
}

/// Where the money of one period sat and how it moved: one row per active
/// account ("nguồn tiền"). Amounts are in the account's own currency, matching
/// the balance shown on the dashboard; `*_base_minor` fields are VND.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceAccountFlow {
    pub account_id: Uuid,
    pub name: String,
    pub account_type: String,
    pub currency: String,
    /// Balance at the start of the period (before `from`).
    pub opening_minor: i64,
    /// Confirmed money in during the period, including internal transfers.
    pub inflow_minor: i64,
    /// Confirmed money out during the period (positive magnitude), including
    /// internal transfers.
    pub outflow_minor: i64,
    pub net_minor: i64,
    /// Balance at the end of the period (`opening + inflow - outflow`).
    pub closing_minor: i64,
    /// Money in/out in base VND (also includes internal transfers).
    pub inflow_base_minor: i64,
    pub outflow_base_minor: i64,
    pub net_base_minor: i64,
    pub transaction_count: i64,
}

/// One income source (category) feeding the period's money in. Internal
/// transfers are excluded so moving money between own accounts is not income.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IncomeSource {
    pub category_id: Option<Uuid>,
    pub name: String,
    pub total_minor: i64,
    pub transaction_count: i64,
}

/// Compact bucket for the week/month history strip.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceFlowPoint {
    pub key: String,
    pub label: String,
    pub from: String,
    pub to: String,
    /// Income/expense excluding transfers and merged/deleted/pending rows.
    pub inflow_minor: i64,
    pub outflow_minor: i64,
    pub net_minor: i64,
    pub transaction_count: i64,
}

/// One confirmed, non-transfer transaction inside the period with its stored
/// receipt/notification details, so the report lists each invoice instead of
/// only totals. Oldest first (report reading order).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceFlowTransaction {
    pub id: Uuid,
    pub occurred_date: String,
    pub note: Option<String>,
    pub category_name: Option<String>,
    pub account_name: String,
    pub currency: String,
    /// Signed original-currency amount (negative = money out).
    pub amount_minor: i64,
    /// Signed VND value for every report total.
    pub base_amount_minor: i64,
    pub fx_rate_num: Option<i64>,
    pub fx_rate_den: Option<i64>,
    pub vat_minor: Option<i64>,
    pub business_party: Option<String>,
    pub invoice_number: Option<String>,
    /// `personal` or `business` (classification scope).
    pub scope: Option<String>,
    /// OCR receipt lines/fields, notification fields or statement row, when stored.
    pub details: Option<TransactionDetails>,
    pub has_receipt_image: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceFlowReport {
    pub kind: FlowPeriodKind,
    pub key: String,
    pub label: String,
    pub from: String,
    pub to: String,
    pub currency: String,
    /// Income/expense for the period excluding internal transfers.
    pub inflow_minor: i64,
    pub outflow_minor: i64,
    pub net_minor: i64,
    pub transaction_count: i64,
    pub accounts: Vec<SourceAccountFlow>,
    pub income_sources: Vec<IncomeSource>,
    /// Every confirmed non-transfer transaction in the period with its details.
    pub transactions: Vec<SourceFlowTransaction>,
    /// Oldest first, ends with the selected period (when history > 0).
    pub history: Vec<SourceFlowPoint>,
}

/// One category's share of spending counted against a budget (a budget on a
/// parent category includes its children).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BudgetCategoryUsage {
    pub category_id: Option<Uuid>,
    pub name: String,
    pub spent_minor: i64,
    pub transaction_count: i64,
}

/// Monthly budget vs actual confirmed spending. `spent_minor` counts
/// confirmed, non-transfer, non-merged, non-deleted expenses (VND base) in
/// `month`; `projected_minor` adds recurring rules that are still due later
/// this month so the user sees an overspend risk before it happens.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BudgetProgress {
    pub budget_id: Uuid,
    pub category_id: Option<Uuid>,
    pub category_name: String,
    pub start_date: String,
    pub month: String,
    pub limit_minor: i64,
    pub spent_minor: i64,
    pub remaining_minor: i64,
    /// Rounded percentage of the limit spent (may exceed 100).
    pub percent: i64,
    pub over_budget: bool,
    pub rollover: bool,
    /// Active recurring expenses still due after today and inside the month.
    pub recurring_forecast_minor: i64,
    pub projected_minor: i64,
    pub by_category: Vec<BudgetCategoryUsage>,
}

/// Balances per account: opening balance plus confirmed, non-merged, non-deleted
/// rows. Pending rows are counted separately so the UI can show "3 chờ duyệt".
pub fn account_balances(conn: &Connection, ledger_id: Uuid) -> Result<Vec<AccountBalance>> {
    let mut stmt = conn.prepare(
        "SELECT a.id, a.name, a.currency, a.opening_balance_minor,
                a.opening_balance_minor + COALESCE(SUM(
                  CASE WHEN t.status = 'confirmed' THEN
                    CASE WHEN a.currency = 'VND'
                         THEN COALESCE(t.base_amount_minor, t.amount_minor)
                         ELSE t.amount_minor END
                  ELSE 0 END), 0),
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
        "SELECT COALESCE(SUM(CASE WHEN base_amount_minor > 0 THEN base_amount_minor ELSE 0 END), 0),
                COALESCE(-SUM(CASE WHEN base_amount_minor < 0 THEN base_amount_minor ELSE 0 END), 0),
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
                SUM(ABS(base_amount_minor)), COUNT(*)
         FROM transactions t
         LEFT JOIN categories c ON c.id = t.category_id
         WHERE t.ledger_id = ?1 AND t.status = 'confirmed' AND t.deleted_at IS NULL
           AND t.merged_into_id IS NULL AND t.transfer_group_id IS NULL
           AND t.occurred_date BETWEEN ?2 AND ?3 AND t.base_amount_minor < 0
         GROUP BY c.id
         ORDER BY SUM(ABS(t.base_amount_minor)) DESC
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
                COALESCE(SUM(CASE WHEN base_amount_minor > 0 THEN base_amount_minor ELSE 0 END), 0),
                COALESCE(-SUM(CASE WHEN base_amount_minor < 0 THEN base_amount_minor ELSE 0 END), 0)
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

/// Compares the latest checkpoint with the balance the app computes *as of*
/// the checkpoint date (opening + confirmed rows up to `as_of`). Non-zero
/// deltas mean a statement row is missing/doubled or later rows are still
/// pending. Transactions dated after `as_of` never count, so a month-end
/// checkpoint stays valid while the next month is being entered.
pub fn checkpoint_drift(conn: &Connection, ledger_id: Uuid) -> Result<Vec<CheckpointDrift>> {
    let mut stmt = conn.prepare(
        "SELECT a.id, a.name, cp.as_of, cp.balance_minor, cp.currency,
                a.opening_balance_minor + COALESCE(SUM(
                  CASE WHEN t.status = 'confirmed' AND t.occurred_date <= cp.as_of THEN
                    CASE WHEN a.currency = 'VND'
                         THEN COALESCE(t.base_amount_minor, t.amount_minor)
                         ELSE t.amount_minor END
                  ELSE 0 END), 0)
         FROM accounts a
         JOIN (
           SELECT account_id, as_of, balance_minor, currency,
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
        let computed: i64 = row.get(5)?;
        Ok(CheckpointDrift {
            account_id: parse_uuid(row.get::<_, String>(0)?)?,
            name: row.get(1)?,
            as_of: row.get(2)?,
            currency: row.get(4)?,
            checkpoint_minor: checkpoint,
            computed_minor: computed,
            delta_minor: computed - checkpoint,
            pending_rows: Vec::new(),
            pending_sum_minor: 0,
            gaps: Vec::new(),
        })
    })?;
    let mut out: Vec<CheckpointDrift> = rows.collect::<std::result::Result<Vec<_>, _>>()?;
    for row in &mut out {
        row.pending_rows = pending_rows_up_to(conn, row.account_id, &row.as_of)?;
        row.pending_sum_minor = row.pending_rows.iter().map(|item| item.amount_minor).sum();
        row.gaps = statement_chain_gaps(conn, row.account_id, &row.as_of)?;
    }
    Ok(out)
}

/// Pending rows that would enter the balance if approved, dated up to `as_of`.
fn pending_rows_up_to(
    conn: &Connection,
    account_id: Uuid,
    as_of: &str,
) -> Result<Vec<DriftPendingRow>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.occurred_date, t.note,
                CASE WHEN a.currency = 'VND'
                     THEN COALESCE(t.base_amount_minor, t.amount_minor)
                     ELSE t.amount_minor END
         FROM transactions t
         JOIN accounts a ON a.id = t.account_id
         WHERE t.account_id = ?1 AND t.status = 'pending' AND t.deleted_at IS NULL
           AND t.merged_into_id IS NULL AND t.occurred_date <= ?2
         ORDER BY t.occurred_date, t.id",
    )?;
    let rows = stmt.query_map(rusqlite::params![account_id.to_string(), as_of], |row| {
        Ok(DriftPendingRow {
            id: parse_uuid(row.get::<_, String>(0)?)?,
            occurred_date: row.get(1)?,
            note: row.get(2)?,
            amount_minor: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

/// Consecutive imported rows (date, then insertion order) should satisfy
/// `prev.balance_after + row.amount == row.balance_after`. Where they do not,
/// the statement itself is missing rows (or rows failed/were removed). The
/// gap's signed difference is the net amount of the missing rows.
fn statement_chain_gaps(
    conn: &Connection,
    account_id: Uuid,
    as_of: &str,
) -> Result<Vec<StatementChainGap>> {
    let mut stmt = conn.prepare(
        "SELECT t.occurred_date,
                CASE WHEN a.currency = 'VND'
                     THEN COALESCE(t.base_amount_minor, t.amount_minor)
                     ELSE t.amount_minor END,
                t.balance_after_minor
         FROM transactions t
         JOIN accounts a ON a.id = t.account_id
         WHERE t.account_id = ?1 AND t.deleted_at IS NULL AND t.merged_into_id IS NULL
           AND t.import_batch_id IS NOT NULL AND t.balance_after_minor IS NOT NULL
           AND t.occurred_date <= ?2
         ORDER BY t.occurred_date, t.id",
    )?;
    let rows = stmt.query_map(rusqlite::params![account_id.to_string(), as_of], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;
    let mut gaps = Vec::new();
    let mut previous: Option<(String, i64)> = None;
    for row in rows {
        let (date, amount_minor, balance_after_minor) = row?;
        if let Some((prev_date, prev_balance)) = &previous {
            let expected = prev_balance.saturating_add(amount_minor);
            if expected != balance_after_minor {
                gaps.push(StatementChainGap {
                    from_date: prev_date.clone(),
                    to_date: date.clone(),
                    from_balance_minor: *prev_balance,
                    to_balance_minor: balance_after_minor,
                    missing_minor: balance_after_minor.saturating_sub(expected),
                });
            }
        }
        previous = Some((date, balance_after_minor));
    }
    Ok(gaps)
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

/// Personal vs business expense split for a date range. Pending, merged,
/// deleted and transfer rows never count; rows without a scope are reported
/// separately so forgotten classifications cannot hide spending.
pub fn scope_split(conn: &Connection, ledger_id: Uuid, from: &str, to: &str) -> Result<ScopeSplit> {
    let mut stmt = conn.prepare(
        "SELECT
           COALESCE(SUM(CASE WHEN base_amount_minor > 0 AND scope = 'personal'
                             THEN base_amount_minor ELSE 0 END), 0),
           COALESCE(-SUM(CASE WHEN base_amount_minor < 0 AND scope = 'personal'
                              THEN base_amount_minor ELSE 0 END), 0),
           COALESCE(SUM(CASE WHEN base_amount_minor > 0 AND scope = 'business'
                             THEN base_amount_minor ELSE 0 END), 0),
           COALESCE(-SUM(CASE WHEN base_amount_minor < 0 AND scope = 'business'
                              THEN base_amount_minor ELSE 0 END), 0),
           COALESCE(-SUM(CASE WHEN base_amount_minor < 0 AND scope IS NULL
                              THEN base_amount_minor ELSE 0 END), 0)
         FROM transactions
         WHERE ledger_id = ?1 AND status = 'confirmed' AND deleted_at IS NULL
           AND merged_into_id IS NULL AND transfer_group_id IS NULL
           AND occurred_date BETWEEN ?2 AND ?3",
    )?;
    let (personal_income, personal_expense, business_income, business_expense, unclassified) = stmt
        .query_row(rusqlite::params![ledger_id.to_string(), from, to], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })?;
    Ok(ScopeSplit {
        currency: base_currency(conn, ledger_id)?.unwrap_or_else(|| "VND".into()),
        personal_income_minor: personal_income,
        personal_expense_minor: personal_expense,
        business_income_minor: business_income,
        business_expense_minor: business_expense,
        unclassified_expense_minor: unclassified,
    })
}

/// One point per month with the personal/business split (oldest first).
pub fn monthly_scope_series(
    conn: &Connection,
    ledger_id: Uuid,
    from: &str,
    to: &str,
) -> Result<Vec<MonthlyScopePoint>> {
    let mut stmt = conn.prepare(
        "SELECT substr(occurred_date, 1, 7) AS month,
                COALESCE(-SUM(CASE WHEN base_amount_minor < 0 AND scope = 'personal'
                                   THEN base_amount_minor ELSE 0 END), 0),
                COALESCE(-SUM(CASE WHEN base_amount_minor < 0 AND scope = 'business'
                                   THEN base_amount_minor ELSE 0 END), 0),
                COALESCE(-SUM(CASE WHEN base_amount_minor < 0 AND scope IS NULL
                                   THEN base_amount_minor ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN base_amount_minor > 0 THEN base_amount_minor ELSE 0 END), 0)
         FROM transactions
         WHERE ledger_id = ?1 AND status = 'confirmed' AND deleted_at IS NULL
           AND merged_into_id IS NULL AND transfer_group_id IS NULL
           AND occurred_date BETWEEN ?2 AND ?3
         GROUP BY month
         ORDER BY month ASC",
    )?;
    let rows = stmt.query_map(rusqlite::params![ledger_id.to_string(), from, to], |row| {
        Ok(MonthlyScopePoint {
            month: row.get(0)?,
            personal_expense_minor: row.get(1)?,
            business_expense_minor: row.get(2)?,
            unclassified_expense_minor: row.get(3)?,
            income_minor: row.get(4)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

// ---------------------------------------------------------------------------
// Money sources (nguồn tiền) by week / month
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct FlowPeriod {
    key: String,
    label: String,
    from: String,
    to: String,
}

fn parse_anchor(anchor: &str) -> Result<time::Date> {
    xu_domain::timeutil::parse_date(anchor)
        .map_err(|error| AnalyticsError::Other(format!("ngày không hợp lệ {anchor:?}: {error}")))
}

fn short_dmy(date: time::Date) -> String {
    format!("{:02}/{:02}", date.day(), u8::from(date.month()))
}

fn short_dmy_year(date: time::Date) -> String {
    format!(
        "{:02}/{:02}/{:04}",
        date.day(),
        u8::from(date.month()),
        date.year()
    )
}

/// Period containing `anchor`: Monday–Sunday for a week, calendar month for a
/// month. `key` is stable and used to remember which weekly report the user
/// already acknowledged.
fn flow_period(kind: FlowPeriodKind, anchor: time::Date) -> FlowPeriod {
    use time::{Date, Duration, Month};
    match kind {
        FlowPeriodKind::Week => {
            let offset = anchor.weekday().number_days_from_monday() as i64;
            let start = anchor - Duration::days(offset);
            let end = start + Duration::days(6);
            FlowPeriod {
                key: format!("week-{}", xu_domain::timeutil::date_to_string(start)),
                label: format!("Tuần {} – {}", short_dmy(start), short_dmy_year(end)),
                from: xu_domain::timeutil::date_to_string(start),
                to: xu_domain::timeutil::date_to_string(end),
            }
        }
        FlowPeriodKind::Month => {
            let first = Date::from_calendar_date(anchor.year(), anchor.month(), 1)
                .expect("day 1 is valid for every month");
            let (next_year, next_month) = if u8::from(anchor.month()) == 12 {
                (anchor.year() + 1, 1u8)
            } else {
                (anchor.year(), u8::from(anchor.month()) + 1)
            };
            let next_first = Date::from_calendar_date(
                next_year,
                Month::try_from(next_month).expect("month 1..=12"),
                1,
            )
            .expect("first day is valid");
            let end = next_first - Duration::days(1);
            FlowPeriod {
                key: format!("month-{:04}-{:02}", anchor.year(), u8::from(anchor.month())),
                label: format!("Tháng {:02}/{:04}", u8::from(anchor.month()), anchor.year()),
                from: xu_domain::timeutil::date_to_string(first),
                to: xu_domain::timeutil::date_to_string(end),
            }
        }
    }
}

fn shift_anchor(kind: FlowPeriodKind, anchor: time::Date, periods_back: u32) -> time::Date {
    use time::{Date, Duration, Month};
    match kind {
        FlowPeriodKind::Week => anchor - Duration::weeks(i64::from(periods_back)),
        FlowPeriodKind::Month => {
            let months = i64::from(anchor.year()) * 12 + i64::from(u8::from(anchor.month()))
                - 1
                - i64::from(periods_back);
            let year = months.div_euclid(12) as i32;
            let month = (months.rem_euclid(12) + 1) as u8;
            Date::from_calendar_date(year, Month::try_from(month).expect("month 1..=12"), 1)
                .expect("first day is valid")
        }
    }
}

fn source_accounts(
    conn: &Connection,
    ledger_id: Uuid,
    from: &str,
    to: &str,
) -> Result<Vec<SourceAccountFlow>> {
    let accounts: Vec<(Uuid, String, String, String, i64)> = {
        let mut stmt = conn.prepare(
            "SELECT id, name, type, currency, opening_balance_minor
             FROM accounts
             WHERE ledger_id = ?1 AND deleted_at IS NULL AND is_archived = 0
             ORDER BY type, name",
        )?;
        let rows = stmt.query_map([ledger_id.to_string()], |row| {
            Ok((
                parse_uuid(row.get::<_, String>(0)?)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
    };

    let mut out = Vec::with_capacity(accounts.len());
    for (account_id, name, account_type, currency, opening_balance) in accounts {
        // Same effective amount rule as `account_balances`: VND accounts move
        // by base VND, foreign accounts by their own currency.
        let (opening_delta, inflow, outflow, count): (i64, i64, i64, i64) = conn.query_row(
            "SELECT
               COALESCE(SUM(CASE WHEN t.occurred_date < ?2 THEN
                 CASE WHEN ?3 = 'VND' THEN COALESCE(t.base_amount_minor, t.amount_minor)
                      ELSE t.amount_minor END
                 ELSE 0 END), 0),
               COALESCE(SUM(CASE WHEN t.occurred_date BETWEEN ?2 AND ?4 AND
                 (CASE WHEN ?3 = 'VND' THEN COALESCE(t.base_amount_minor, t.amount_minor)
                       ELSE t.amount_minor END) > 0 THEN
                 CASE WHEN ?3 = 'VND' THEN COALESCE(t.base_amount_minor, t.amount_minor)
                      ELSE t.amount_minor END
                 ELSE 0 END), 0),
               COALESCE(-SUM(CASE WHEN t.occurred_date BETWEEN ?2 AND ?4 AND
                 (CASE WHEN ?3 = 'VND' THEN COALESCE(t.base_amount_minor, t.amount_minor)
                       ELSE t.amount_minor END) < 0 THEN
                 CASE WHEN ?3 = 'VND' THEN COALESCE(t.base_amount_minor, t.amount_minor)
                      ELSE t.amount_minor END
                 ELSE 0 END), 0),
               COALESCE(SUM(CASE WHEN t.occurred_date BETWEEN ?2 AND ?4 THEN 1 ELSE 0 END), 0)
             FROM transactions t
             WHERE t.ledger_id = ?1 AND t.account_id = ?5 AND t.status = 'confirmed'
               AND t.deleted_at IS NULL AND t.merged_into_id IS NULL",
            rusqlite::params![
                ledger_id.to_string(),
                from,
                currency,
                to,
                account_id.to_string()
            ],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        let (inflow_base, outflow_base): (i64, i64) = conn.query_row(
            "SELECT
               COALESCE(SUM(CASE WHEN t.base_amount_minor > 0 THEN t.base_amount_minor ELSE 0 END), 0),
               COALESCE(-SUM(CASE WHEN t.base_amount_minor < 0 THEN t.base_amount_minor ELSE 0 END), 0)
             FROM transactions t
             WHERE t.ledger_id = ?1 AND t.account_id = ?2 AND t.status = 'confirmed'
               AND t.deleted_at IS NULL AND t.merged_into_id IS NULL
               AND t.occurred_date BETWEEN ?3 AND ?4",
            rusqlite::params![ledger_id.to_string(), account_id.to_string(), from, to],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let opening = opening_balance.saturating_add(opening_delta);
        let net = inflow.saturating_sub(outflow);
        out.push(SourceAccountFlow {
            account_id,
            name,
            account_type,
            currency,
            opening_minor: opening,
            inflow_minor: inflow,
            outflow_minor: outflow,
            net_minor: net,
            closing_minor: opening.saturating_add(net),
            inflow_base_minor: inflow_base,
            outflow_base_minor: outflow_base,
            net_base_minor: inflow_base.saturating_sub(outflow_base),
            transaction_count: count,
        });
    }
    Ok(out)
}

fn income_sources(
    conn: &Connection,
    ledger_id: Uuid,
    from: &str,
    to: &str,
) -> Result<Vec<IncomeSource>> {
    let mut stmt = conn.prepare(
        "SELECT c.id, COALESCE(c.name, 'Chưa phân loại'),
                COALESCE(SUM(COALESCE(t.base_amount_minor, t.amount_minor)), 0),
                COUNT(*)
         FROM transactions t
         LEFT JOIN categories c ON c.id = t.category_id
         WHERE t.ledger_id = ?1 AND t.status = 'confirmed' AND t.deleted_at IS NULL
           AND t.merged_into_id IS NULL AND t.transfer_group_id IS NULL
           AND COALESCE(t.base_amount_minor, t.amount_minor) > 0
           AND t.occurred_date BETWEEN ?2 AND ?3
         GROUP BY c.id
         ORDER BY SUM(COALESCE(t.base_amount_minor, t.amount_minor)) DESC, COALESCE(c.name, '')",
    )?;
    let rows = stmt.query_map(rusqlite::params![ledger_id.to_string(), from, to], |row| {
        Ok(IncomeSource {
            category_id: parse_opt_uuid(row.get::<_, Option<String>>(0)?)?,
            name: row.get(1)?,
            total_minor: row.get(2)?,
            transaction_count: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

/// Every confirmed, non-transfer transaction in `from..=to` with its stored
/// receipt/notification details, oldest first. Matches the exact population
/// counted by `cashflow` so the detail list reconciles with the report totals.
fn period_transactions(
    conn: &Connection,
    ledger_id: Uuid,
    from: &str,
    to: &str,
) -> Result<Vec<SourceFlowTransaction>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.occurred_date, t.note, c.name, a.name,
                t.currency, t.amount_minor,
                COALESCE(t.base_amount_minor, t.amount_minor),
                t.fx_rate_num, t.fx_rate_den, t.vat_minor,
                t.business_party, t.invoice_number, t.scope, t.details_json,
                EXISTS(SELECT 1 FROM receipt_images r
                       WHERE r.transaction_id = t.id AND r.deleted_at IS NULL)
         FROM transactions t
         JOIN accounts a ON a.id = t.account_id
         LEFT JOIN categories c ON c.id = t.category_id
         WHERE t.ledger_id = ?1 AND t.status = 'confirmed'
           AND t.deleted_at IS NULL AND t.merged_into_id IS NULL
           AND t.transfer_group_id IS NULL
           AND t.occurred_date BETWEEN ?2 AND ?3
         ORDER BY t.occurred_date ASC, t.occurred_at ASC, t.id ASC",
    )?;
    let rows = stmt.query_map(rusqlite::params![ledger_id.to_string(), from, to], |row| {
        Ok((
            parse_uuid(row.get::<_, String>(0)?)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, String>(5)?,
            row.get::<_, i64>(6)?,
            row.get::<_, i64>(7)?,
            row.get::<_, Option<i64>>(8)?,
            row.get::<_, Option<i64>>(9)?,
            row.get::<_, Option<i64>>(10)?,
            row.get::<_, Option<String>>(11)?,
            row.get::<_, Option<String>>(12)?,
            row.get::<_, Option<String>>(13)?,
            row.get::<_, Option<String>>(14)?,
            row.get::<_, i64>(15)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (
            id,
            occurred_date,
            note,
            category_name,
            account_name,
            currency,
            amount_minor,
            base_amount_minor,
            fx_rate_num,
            fx_rate_den,
            vat_minor,
            business_party,
            invoice_number,
            scope,
            details_json,
            has_image,
        ) = row?;
        let details = details_json
            .as_deref()
            .and_then(|raw| serde_json::from_str::<TransactionDetails>(raw).ok());
        out.push(SourceFlowTransaction {
            id,
            occurred_date,
            note,
            category_name,
            account_name,
            currency,
            amount_minor,
            base_amount_minor,
            fx_rate_num,
            fx_rate_den,
            vat_minor,
            business_party,
            invoice_number,
            scope,
            details,
            has_receipt_image: has_image != 0,
        });
    }
    Ok(out)
}

/// Money sources for one week/month: per-account opening/in/out/closing and
/// income grouped by category, plus the detailed invoice list of the period
/// and a compact history of previous periods. Pending/deleted/merged rows
/// never count; internal transfers affect account balances but are excluded
/// from income/expense totals, income sources and the invoice list.
pub fn source_flow_report(
    conn: &Connection,
    ledger_id: Uuid,
    kind: FlowPeriodKind,
    anchor: &str,
    history_periods: u32,
) -> Result<SourceFlowReport> {
    let date = parse_anchor(anchor)?;
    let period = flow_period(kind, date);
    let flow = cashflow(conn, ledger_id, &period.from, &period.to)?;
    let accounts = source_accounts(conn, ledger_id, &period.from, &period.to)?;
    let income_sources = income_sources(conn, ledger_id, &period.from, &period.to)?;
    let transactions = period_transactions(conn, ledger_id, &period.from, &period.to)?;
    let mut history = Vec::new();
    for index in (0..history_periods.min(60)).rev() {
        let bucket = flow_period(kind, shift_anchor(kind, date, index));
        let bucket_flow = cashflow(conn, ledger_id, &bucket.from, &bucket.to)?;
        history.push(SourceFlowPoint {
            key: bucket.key,
            label: bucket.label,
            from: bucket.from,
            to: bucket.to,
            inflow_minor: bucket_flow.income_minor,
            outflow_minor: bucket_flow.expense_minor,
            net_minor: bucket_flow.net_minor,
            transaction_count: bucket_flow.transaction_count,
        });
    }
    Ok(SourceFlowReport {
        kind,
        key: period.key,
        label: period.label,
        from: period.from,
        to: period.to,
        currency: flow.currency,
        inflow_minor: flow.income_minor,
        outflow_minor: flow.expense_minor,
        net_minor: flow.net_minor,
        transaction_count: flow.transaction_count,
        accounts,
        income_sources,
        transactions,
        history,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ForecastFreq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

fn parse_simple_rrule(rrule: &str) -> Option<(ForecastFreq, i64)> {
    let mut freq = None;
    let mut interval = 1i64;
    for token in rrule.split(';').map(str::trim).filter(|t| !t.is_empty()) {
        let (key, value) = token.split_once('=')?;
        match key.trim().to_ascii_uppercase().as_str() {
            "FREQ" => {
                freq = Some(match value.trim().to_ascii_uppercase().as_str() {
                    "DAILY" => ForecastFreq::Daily,
                    "WEEKLY" => ForecastFreq::Weekly,
                    "MONTHLY" => ForecastFreq::Monthly,
                    "YEARLY" => ForecastFreq::Yearly,
                    _ => return None,
                });
            }
            "INTERVAL" => {
                interval = value.trim().parse().ok()?;
                if !(1..=365).contains(&interval) {
                    return None;
                }
            }
            _ => return None,
        }
    }
    Some((freq?, interval))
}

fn forecast_days_in_month(year: i32, month: time::Month) -> u8 {
    match u8::from(month) {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        _ => 28,
    }
}

/// Mirrors `xu_storage::repo::recurring::next_recurrence` for forecast math.
fn forecast_next(date: time::Date, freq: ForecastFreq, interval: i64) -> Option<time::Date> {
    use time::{Date, Duration, Month};
    match freq {
        ForecastFreq::Daily => date.checked_add(Duration::days(interval)),
        ForecastFreq::Weekly => date.checked_add(Duration::days(7 * interval)),
        ForecastFreq::Monthly => {
            let total =
                i64::from(date.year()) * 12 + i64::from(u8::from(date.month())) - 1 + interval;
            let year = i32::try_from(total.div_euclid(12)).ok()?;
            let month = Month::try_from(u8::try_from(total.rem_euclid(12) + 1).ok()?).ok()?;
            let day = date.day().min(forecast_days_in_month(year, month));
            Date::from_calendar_date(year, month, day).ok()
        }
        ForecastFreq::Yearly => {
            let year = date.year().checked_add(i32::try_from(interval).ok()?)?;
            let month = date.month();
            let day = date.day().min(forecast_days_in_month(year, month));
            Date::from_calendar_date(year, month, day).ok()
        }
    }
}

fn forecast_occurrences(
    rrule: &str,
    next_due: time::Date,
    start: time::Date,
    end: time::Date,
) -> i64 {
    let Some((freq, interval)) = parse_simple_rrule(rrule) else {
        return 0;
    };
    let mut due = next_due;
    let mut guard = 0;
    while due < start && guard < 5_000 {
        let Some(next) = forecast_next(due, freq, interval) else {
            return 0;
        };
        due = next;
        guard += 1;
    }
    let mut count = 0;
    while due <= end && guard < 10_000 {
        count += 1;
        let Some(next) = forecast_next(due, freq, interval) else {
            break;
        };
        due = next;
        guard += 1;
    }
    count
}

/// Budget vs actual for one calendar month (`month` = `YYYY-MM`). For every
/// category (and the whole ledger when `category_id` is `None`) the newest
/// monthly budget starting on or before the month applies. A budget on a
/// parent category counts its children's expenses. Transfers, pending,
/// deleted and merged rows never count. `today` (`YYYY-MM-DD`) anchors the
/// recurring forecast: only occurrences after today are still projected.
pub fn budget_progress(
    conn: &Connection,
    ledger_id: Uuid,
    month: &str,
    today: &str,
) -> Result<Vec<BudgetProgress>> {
    use std::collections::HashMap;
    use time::{Date, Duration, Month};

    let (year_raw, month_raw) = month
        .split_once('-')
        .ok_or_else(|| AnalyticsError::Other(format!("tháng không hợp lệ: {month}")))?;
    let year: i32 = year_raw
        .parse()
        .map_err(|_| AnalyticsError::Other(format!("tháng không hợp lệ: {month}")))?;
    let month_number: u8 = month_raw
        .parse()
        .map_err(|_| AnalyticsError::Other(format!("tháng không hợp lệ: {month}")))?;
    let first = Date::from_calendar_date(
        year,
        Month::try_from(month_number)
            .map_err(|_| AnalyticsError::Other(format!("tháng không hợp lệ: {month}")))?,
        1,
    )
    .map_err(|_| AnalyticsError::Other(format!("tháng không hợp lệ: {month}")))?;
    let (next_year, next_month) = if month_number == 12 {
        (year + 1, 1u8)
    } else {
        (year, month_number + 1)
    };
    let next_first = Date::from_calendar_date(next_year, Month::try_from(next_month).unwrap(), 1)
        .map_err(|_| AnalyticsError::Other(format!("tháng không hợp lệ: {month}")))?;
    let from = xu_domain::timeutil::date_to_string(first);
    let to = xu_domain::timeutil::date_to_string(next_first - Duration::days(1));

    // Categories (id → (parent_id, name)).
    let mut categories: HashMap<Uuid, (Option<Uuid>, String)> = HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, parent_id, name FROM categories
             WHERE ledger_id = ?1 AND deleted_at IS NULL",
        )?;
        let rows = stmt.query_map([ledger_id.to_string()], |row| {
            Ok((
                parse_uuid(row.get::<_, String>(0)?)?,
                parse_opt_uuid(row.get::<_, Option<String>>(1)?)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (id, parent, name) = row?;
            categories.insert(id, (parent, name));
        }
    }

    // Newest applicable monthly budget per category key.
    let mut effective: HashMap<Option<Uuid>, (Uuid, Option<Uuid>, String, i64, bool)> =
        HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, category_id, start_date, limit_minor, rollover
             FROM budgets
             WHERE ledger_id = ?1 AND deleted_at IS NULL AND period = 'monthly'
               AND substr(start_date, 1, 7) <= ?2
             ORDER BY start_date ASC, created_at ASC, id ASC",
        )?;
        let rows = stmt.query_map(
            rusqlite::params![
                ledger_id.to_string(),
                format!("{year:04}-{month_number:02}")
            ],
            |row| {
                Ok((
                    parse_uuid(row.get::<_, String>(0)?)?,
                    parse_opt_uuid(row.get::<_, Option<String>>(1)?)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)? != 0,
                ))
            },
        )?;
        for row in rows {
            let (id, category_id, start_date, limit_minor, rollover) = row?;
            effective.insert(
                category_id,
                (id, category_id, start_date, limit_minor, rollover),
            );
        }
    }
    if effective.is_empty() {
        return Ok(Vec::new());
    }

    // Confirmed expenses in the month, in VND.
    let mut expenses: Vec<(Option<Uuid>, i64)> = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT category_id, COALESCE(base_amount_minor, amount_minor)
             FROM transactions
             WHERE ledger_id = ?1 AND status = 'confirmed' AND deleted_at IS NULL
               AND merged_into_id IS NULL AND transfer_group_id IS NULL
               AND occurred_date BETWEEN ?2 AND ?3
               AND COALESCE(base_amount_minor, amount_minor) < 0",
        )?;
        let rows = stmt.query_map(rusqlite::params![ledger_id.to_string(), from, to], |row| {
            Ok((
                parse_opt_uuid(row.get::<_, Option<String>>(0)?)?,
                row.get::<_, i64>(1)?,
            ))
        })?;
        for row in rows {
            let (category, base) = row?;
            expenses.push((category, -base));
        }
    }

    // Active recurring VND expenses for the forecast.
    let mut rules: Vec<(Option<Uuid>, i64, String, String)> = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT category_id, amount_minor, rrule, next_due FROM recurring
             WHERE ledger_id = ?1 AND deleted_at IS NULL AND status = 'active'
               AND amount_minor < 0 AND currency = 'VND'",
        )?;
        let rows = stmt.query_map([ledger_id.to_string()], |row| {
            Ok((
                parse_opt_uuid(row.get::<_, Option<String>>(0)?)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        for row in rows {
            rules.push(row?);
        }
    }

    let today = xu_domain::timeutil::parse_date(today)
        .map_err(|error| AnalyticsError::Other(format!("ngày hiện tại không hợp lệ: {error}")))?;
    let forecast_start = if today < first {
        Some(first)
    } else if today < next_first - Duration::days(1) {
        Some(today + Duration::days(1))
    } else {
        None
    };

    let in_scope = |budget_category: Option<Uuid>, category: Option<Uuid>| -> bool {
        match budget_category {
            None => true,
            Some(parent) => {
                category == Some(parent)
                    || category
                        .and_then(|id| categories.get(&id))
                        .and_then(|(parent_id, _)| *parent_id)
                        == Some(parent)
            }
        }
    };

    let mut out = Vec::with_capacity(effective.len());
    for (budget_id, budget_category, start_date, limit_minor, rollover) in effective.into_values() {
        let mut spent = 0i64;
        let mut breakdown: HashMap<Option<Uuid>, (i64, i64)> = HashMap::new();
        for (category, amount) in &expenses {
            if !in_scope(budget_category, *category) {
                continue;
            }
            spent = spent.saturating_add(*amount);
            let entry = breakdown.entry(*category).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(*amount);
            entry.1 += 1;
        }
        let forecast = match forecast_start {
            Some(start) => rules
                .iter()
                .filter(|(category, ..)| in_scope(budget_category, *category))
                .map(|(_, amount, rrule, next_due)| {
                    let Ok(due) = xu_domain::timeutil::parse_date(next_due) else {
                        return 0;
                    };
                    forecast_occurrences(rrule, due, start, next_first - Duration::days(1))
                        * amount.abs()
                })
                .sum(),
            None => 0,
        };
        let remaining = limit_minor - spent;
        let percent = if limit_minor > 0 {
            ((i128::from(spent) * 100 + i128::from(limit_minor) / 2) / i128::from(limit_minor))
                as i64
        } else {
            0
        };
        let mut by_category: Vec<BudgetCategoryUsage> = breakdown
            .into_iter()
            .map(
                |(category, (spent_minor, transaction_count))| BudgetCategoryUsage {
                    category_id: category,
                    name: category
                        .and_then(|id| categories.get(&id).map(|(_, name)| name.clone()))
                        .unwrap_or_else(|| "Chưa phân loại".into()),
                    spent_minor,
                    transaction_count,
                },
            )
            .collect();
        by_category.sort_by(|a, b| {
            b.spent_minor
                .cmp(&a.spent_minor)
                .then_with(|| a.name.cmp(&b.name))
        });
        out.push(BudgetProgress {
            budget_id,
            category_id: budget_category,
            category_name: budget_category
                .and_then(|id| categories.get(&id).map(|(_, name)| name.clone()))
                .unwrap_or_else(|| "Tổng chi tiêu".into()),
            start_date,
            month: format!("{year:04}-{month_number:02}"),
            limit_minor,
            spent_minor: spent,
            remaining_minor: remaining,
            percent,
            over_budget: spent > limit_minor,
            rollover,
            recurring_forecast_minor: forecast,
            projected_minor: spent + forecast,
            by_category,
        });
    }
    out.sort_by(|a, b| {
        (a.category_id.is_some(), &a.category_name)
            .cmp(&(b.category_id.is_some(), &b.category_name))
    });
    Ok(out)
}

/// Confirmed business expenses in a range, oldest first, plus the totals the
/// accountant export needs. `vat_minor` is included in `amount_minor`.
pub fn business_report(
    conn: &Connection,
    ledger_id: Uuid,
    from: &str,
    to: &str,
) -> Result<BusinessReport> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.occurred_date, t.note, c.name, a.name,
                t.business_party, t.invoice_number, COALESCE(t.vat_minor, 0),
                t.amount_minor, t.currency, COALESCE(t.base_amount_minor, t.amount_minor),
                t.fx_rate_num, t.fx_rate_den, t.reimbursable, t.reported_at, t.details_json
         FROM transactions t
         JOIN accounts a ON a.id = t.account_id
         LEFT JOIN categories c ON c.id = t.category_id
         WHERE t.ledger_id = ?1 AND t.scope = 'business' AND t.amount_minor < 0
           AND t.status = 'confirmed' AND t.deleted_at IS NULL
           AND t.merged_into_id IS NULL AND t.transfer_group_id IS NULL
           AND t.occurred_date BETWEEN ?2 AND ?3
         ORDER BY t.occurred_date ASC, t.id ASC",
    )?;
    let mut rows = Vec::new();
    {
        let mapped = stmt.query_map(rusqlite::params![ledger_id.to_string(), from, to], |row| {
            Ok((
                parse_uuid(row.get::<_, String>(0)?)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, i64>(7)?,
                row.get::<_, i64>(8)?,
                row.get::<_, String>(9)?,
                row.get::<_, i64>(10)?,
                row.get::<_, Option<i64>>(11)?,
                row.get::<_, Option<i64>>(12)?,
                row.get::<_, i64>(13)? != 0,
                row.get::<_, Option<String>>(14)?,
                row.get::<_, Option<String>>(15)?,
            ))
        })?;
        for row in mapped {
            let (
                id,
                occurred_date,
                note,
                category_name,
                account_name,
                business_party,
                invoice_number,
                vat_minor,
                amount_minor,
                currency,
                base_amount_minor,
                fx_rate_num,
                fx_rate_den,
                reimbursable,
                reported_at,
                details_json,
            ) = row?;
            let details = details_json
                .as_deref()
                .and_then(|raw| serde_json::from_str::<TransactionDetails>(raw).ok());
            let vat_base_minor = if currency == "VND" {
                vat_minor
            } else {
                match (fx_rate_num, fx_rate_den) {
                    (Some(num), Some(den)) => {
                        let cur = xu_domain::money::Currency::new(&currency)
                            .map_err(|e| AnalyticsError::Other(e.to_string()))?;
                        xu_domain::money::convert_to_vnd(vat_minor, &cur, num, den)
                            .map_err(|e| AnalyticsError::Other(e.to_string()))?
                    }
                    _ => 0,
                }
            };
            rows.push(BusinessExpenseRow {
                id,
                occurred_date,
                note,
                details,
                category_name,
                account_name,
                business_party,
                invoice_number,
                vat_minor,
                vat_base_minor,
                currency,
                amount_minor,
                base_amount_minor,
                fx_rate_num,
                fx_rate_den,
                reimbursable,
                reported_at,
            });
        }
    }

    let mut total_minor = 0i64;
    let mut vat_minor = 0i64;
    let mut reimbursable_minor = 0i64;
    let mut reported_count = 0i64;
    for row in &rows {
        total_minor += -row.base_amount_minor;
        vat_minor += row.vat_base_minor;
        if row.reimbursable {
            reimbursable_minor += -row.base_amount_minor;
        }
        if row.reported_at.is_some() {
            reported_count += 1;
        }
    }

    Ok(BusinessReport {
        currency: base_currency(conn, ledger_id)?.unwrap_or_else(|| "VND".into()),
        from: from.to_string(),
        to: to.to_string(),
        row_count: rows.len() as i64,
        rows,
        total_minor,
        vat_minor,
        reimbursable_minor,
        reported_count,
    })
}

/// CSV for the accountant: UTF-8 BOM so Excel opens Vietnamese correctly,
/// VND integer columns (no separators), dates as `dd/mm/yyyy`, plus the
/// original currency/amount/FX rate of each row for foreign-currency invoices.
pub fn business_report_csv(report: &BusinessReport) -> String {
    let mut out = String::from("\u{feff}");
    out.push_str(
        "Ngày,Diễn giải,Nhóm chi phí,Nhà cung cấp/Nhân viên,Số hóa đơn,\
         Loại tiền gốc,Tiền gốc,Tỷ giá (VND/1 ngoại tệ),\
         Tiền hàng (VND),VAT (VND),Tổng thanh toán (VND),Tài khoản,Hoàn ứng,\
         Đã gửi kế toán\r\n",
    );
    for row in &report.rows {
        let total = -row.base_amount_minor;
        let goods = total - row.vat_base_minor;
        let currency = xu_domain::money::Currency::new(&row.currency).ok();
        let original_amount = format_original_abs(row.amount_minor, currency.as_ref());
        let rate = match (row.fx_rate_num, row.fx_rate_den) {
            (Some(num), Some(den)) => format_rate(num, den),
            _ => String::new(),
        };
        let fields = [
            dmy(&row.occurred_date),
            row.note.clone().unwrap_or_default(),
            row.category_name.clone().unwrap_or_default(),
            row.business_party.clone().unwrap_or_default(),
            row.invoice_number.clone().unwrap_or_default(),
            row.currency.clone(),
            original_amount,
            rate,
            goods.to_string(),
            row.vat_base_minor.to_string(),
            total.to_string(),
            row.account_name.clone(),
            if row.reimbursable { "Có" } else { "Không" }.to_string(),
            row.reported_at
                .as_deref()
                .map(|date| dmy(date.get(..10).unwrap_or(date)))
                .unwrap_or_default(),
        ];
        out.push_str(&fields.map(|field| csv_escape(&field)).join(","));
        out.push_str("\r\n");
    }
    let total_goods = report.total_minor - report.vat_minor;
    let totals = [
        "TỔNG CỘNG".to_string(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        total_goods.to_string(),
        report.vat_minor.to_string(),
        report.total_minor.to_string(),
        String::new(),
        report.reimbursable_minor.to_string(),
        String::new(),
    ];
    out.push_str(&totals.map(|field| csv_escape(&field)).join(","));
    out.push_str("\r\n");
    out
}

/// Personal spending/income detail for one week or month as CSV (UTF-8 BOM,
/// CRLF for Excel). One row per confirmed non-transfer transaction with its
/// category, account, scope, original currency/amount, FX rate, VND income or
/// expense, VAT and invoice/partner info, plus a totals row matching the
/// on-screen report totals.
pub fn source_flow_csv(report: &SourceFlowReport) -> String {
    let mut out = String::from("\u{feff}");
    out.push_str(
        "Ngày,Diễn giải,Danh mục,Tài khoản,Phân loại,Loại tiền gốc,Số tiền gốc,\
         Tỷ giá (VND/1 ngoại tệ),Thu (VND),Chi (VND),VAT (VND),Số hóa đơn,Đối tác\r\n",
    );
    let mut total_income = 0i64;
    let mut total_expense = 0i64;
    let mut total_vat = 0i64;
    for txn in &report.transactions {
        let currency = xu_domain::money::Currency::new(&txn.currency).ok();
        let original = format_original_abs(txn.amount_minor, currency.as_ref());
        let rate = match (txn.fx_rate_num, txn.fx_rate_den) {
            (Some(num), Some(den)) => format_rate(num, den),
            _ => String::new(),
        };
        let mut income = String::new();
        let mut expense = String::new();
        if txn.base_amount_minor >= 0 {
            income = txn.base_amount_minor.to_string();
            total_income = total_income.saturating_add(txn.base_amount_minor);
        } else {
            expense = (-txn.base_amount_minor).to_string();
            total_expense = total_expense.saturating_add(-txn.base_amount_minor);
        }
        let vat_vnd = match (
            txn.vat_minor,
            currency.as_ref(),
            txn.fx_rate_num,
            txn.fx_rate_den,
        ) {
            (Some(vat), Some(ccy), _, _) if ccy.code() == xu_domain::money::Currency::VND => vat,
            (Some(vat), Some(ccy), Some(num), Some(den)) if (num > 0 && den > 0) => {
                xu_domain::money::convert_to_vnd(vat, ccy, num, den).unwrap_or(0)
            }
            (Some(vat), _, _, _) => vat,
            (None, ..) => 0,
        };
        total_vat = total_vat.saturating_add(vat_vnd);
        let scope = match txn.scope.as_deref() {
            Some("personal") => "Cá nhân",
            Some("business") => "Kinh doanh",
            _ => "",
        };
        let fields = [
            dmy(&txn.occurred_date),
            txn.note.clone().unwrap_or_default(),
            txn.category_name.clone().unwrap_or_default(),
            txn.account_name.clone(),
            scope.to_string(),
            txn.currency.clone(),
            original,
            rate,
            income,
            expense,
            if txn.vat_minor.is_some() {
                vat_vnd.to_string()
            } else {
                String::new()
            },
            txn.invoice_number.clone().unwrap_or_default(),
            txn.business_party.clone().unwrap_or_default(),
        ];
        out.push_str(&fields.map(|field| csv_escape(&field)).join(","));
        out.push_str("\r\n");
    }
    let totals = [
        "TỔNG CỘNG".to_string(),
        report.label.clone(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        total_income.to_string(),
        total_expense.to_string(),
        total_vat.to_string(),
        String::new(),
        String::new(),
    ];
    out.push_str(&totals.map(|field| csv_escape(&field)).join(","));
    out.push_str("\r\n");
    out
}

fn format_original_abs(amount_minor: i64, currency: Option<&xu_domain::money::Currency>) -> String {
    let abs = amount_minor.unsigned_abs();
    let decimals = currency.map(|c| c.minor_unit()).unwrap_or(0);
    if decimals == 0 {
        return abs.to_string();
    }
    let factor = 10u64.pow(decimals);
    format!(
        "{}.{:0width$}",
        abs / factor,
        abs % factor,
        width = decimals as usize
    )
}

fn format_rate(num: i64, den: i64) -> String {
    if den == 0 {
        return String::new();
    }
    let whole = num / den;
    let mut rem = num % den;
    if rem == 0 {
        return whole.to_string();
    }
    let mut frac = String::new();
    for _ in 0..6 {
        rem *= 10;
        let digit = rem / den;
        frac.push_str(&digit.to_string());
        rem %= den;
        if rem == 0 {
            break;
        }
    }
    format!("{whole}.{frac}")
}

fn dmy(iso: &str) -> String {
    if iso.len() >= 10 {
        format!("{}/{}/{}", &iso[8..10], &iso[5..7], &iso[0..4])
    } else {
        iso.to_string()
    }
}

fn csv_escape(value: &str) -> String {
    if value.chars().any(|c| matches!(c, ',' | '"' | '\n' | '\r')) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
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
    use xu_domain::transaction::{DetailField, DetailItem, Source, Status};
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
    fn source_flow_report_tracks_accounts_transfers_and_income_sources() {
        let (db, ledger, account) = fixture();
        let wallet = db
            .create_account(ledger, NewAccount::new("MoMo", AccountType::Ewallet, "VND"))
            .unwrap();
        let out = db
            .create_transaction(
                ledger,
                NewTransaction::new(account, -500_000)
                    .occurred_date("2026-12-04")
                    .status(Status::Confirmed),
            )
            .unwrap();
        let inn = db
            .create_transaction(
                ledger,
                NewTransaction::new(wallet.id, 500_000)
                    .occurred_date("2026-12-04")
                    .status(Status::Confirmed),
            )
            .unwrap();
        db.link_transfer(out.id, inn.id, true).unwrap();

        // Saturday 05/12/2026: week Mon 30/11 – Sun 06/12.
        let week =
            source_flow_report(db.conn(), ledger, FlowPeriodKind::Week, "2026-12-05", 2).unwrap();
        assert_eq!(week.key, "week-2026-11-30");
        assert_eq!(week.label, "Tuần 30/11 – 06/12/2026");
        assert_eq!(week.from, "2026-11-30");
        assert_eq!(week.to, "2026-12-06");
        assert_eq!(week.inflow_minor, 10_000_000);
        assert_eq!(week.outflow_minor, 200_000, "transfer is not an expense");
        assert_eq!(week.net_minor, 9_800_000);
        assert_eq!(week.transaction_count, 4);
        assert_eq!(week.transactions.len(), week.transaction_count as usize);
        assert_eq!(
            week.transactions
                .iter()
                .map(|row| (row.occurred_date.as_str(), row.amount_minor))
                .collect::<Vec<_>>(),
            vec![
                ("2026-11-30", -55_000),
                ("2026-12-02", -45_000),
                ("2026-12-03", -100_000),
                ("2026-12-05", 10_000_000),
            ]
        );
        assert!(
            week.transactions
                .iter()
                .all(|row| row.id != out.id && row.id != inn.id),
            "internal transfer rows stay out of the invoice/detail list"
        );

        let bank = week
            .accounts
            .iter()
            .find(|row| row.account_id == account)
            .unwrap();
        assert_eq!(bank.opening_minor, 1_000_000);
        assert_eq!(bank.inflow_minor, 10_000_000);
        assert_eq!(bank.outflow_minor, 700_000, "expenses + internal transfer");
        assert_eq!(bank.closing_minor, 10_300_000);
        assert_eq!(bank.inflow_base_minor, 10_000_000);
        assert_eq!(bank.outflow_base_minor, 700_000);
        let momo = week
            .accounts
            .iter()
            .find(|row| row.account_id == wallet.id)
            .unwrap();
        assert_eq!(momo.opening_minor, 0);
        assert_eq!(momo.inflow_minor, 500_000);
        assert_eq!(momo.outflow_minor, 0);
        assert_eq!(momo.closing_minor, 500_000);

        assert_eq!(week.income_sources.len(), 1, "{:?}", week.income_sources);
        assert_eq!(week.income_sources[0].name, "Lương");
        assert_eq!(week.income_sources[0].total_minor, 10_000_000);
        assert_eq!(week.income_sources[0].transaction_count, 1);

        assert_eq!(week.history.len(), 2);
        assert_eq!(week.history[0].key, "week-2026-11-23");
        assert_eq!(week.history[0].inflow_minor, 0);
        assert_eq!(week.history[0].outflow_minor, 0);
        assert_eq!(week.history[1].key, "week-2026-11-30");
        assert_eq!(week.history[1].net_minor, 9_800_000);

        let month =
            source_flow_report(db.conn(), ledger, FlowPeriodKind::Month, "2026-12-15", 3).unwrap();
        assert_eq!(month.key, "month-2026-12");
        assert_eq!(month.from, "2026-12-01");
        assert_eq!(month.to, "2026-12-31");
        assert_eq!(month.inflow_minor, 10_000_000);
        assert_eq!(month.outflow_minor, 145_000);
        assert_eq!(month.net_minor, 9_855_000);
        assert_eq!(month.history.len(), 3);
        assert_eq!(
            month
                .history
                .iter()
                .map(|p| p.key.as_str())
                .collect::<Vec<_>>(),
            vec!["month-2026-10", "month-2026-11", "month-2026-12"]
        );
        assert_eq!(month.history[1].outflow_minor, 55_000);
        let bank_month = month
            .accounts
            .iter()
            .find(|row| row.account_id == account)
            .unwrap();
        assert_eq!(bank_month.opening_minor, 945_000);
        assert_eq!(bank_month.closing_minor, 10_300_000);
    }

    #[test]
    fn source_flow_report_includes_invoice_details_and_receipt_image_flag() {
        let (db, ledger, account) = fixture();
        let details = TransactionDetails {
            kind: Some("receipt".into()),
            items: vec![DetailItem {
                name: "Cà phê sữa".into(),
                quantity: Some("2".into()),
                unit_price_minor: Some(25_000),
                amount_minor: Some(50_000),
                raw: Some("Ca phe sua 2 25.000 50.000".into()),
                ..Default::default()
            }],
            fields: vec![DetailField {
                label: "Cửa hàng".into(),
                value: "MOTA CAFE".into(),
            }],
            raw_text: Some("MOTA CAFE\nCa phe sua 2 25.000 50.000".into()),
            source: Some("OCR vi-VN".into()),
        };
        let txn = db
            .create_transaction(
                ledger,
                NewTransaction::new(account, -85_000)
                    .occurred_date("2026-12-04")
                    .occurred_at("2026-12-04T09:00:00.000000Z")
                    .note("MOTA CAFE")
                    .business_party("MOTA CAFE")
                    .invoice_number("111800005")
                    .details(details.clone())
                    .status(Status::Confirmed)
                    .source(Source::Ocr),
            )
            .unwrap();
        db.create_receipt_image(ledger, txn.id, "image/webp", 10, 20, &[1, 2, 3])
            .unwrap();

        let week =
            source_flow_report(db.conn(), ledger, FlowPeriodKind::Week, "2026-12-05", 0).unwrap();
        // The fixture contributes 4 rows in this week; the receipt adds the 5th.
        assert_eq!(week.transactions.len(), week.transaction_count as usize);
        assert_eq!(week.transaction_count, 5);
        let invoice = week
            .transactions
            .iter()
            .find(|row| row.id == txn.id)
            .expect("receipt row in detail list");
        assert_eq!(invoice.occurred_date, "2026-12-04");
        assert_eq!(invoice.note.as_deref(), Some("MOTA CAFE"));
        assert_eq!(invoice.category_name, None);
        assert_eq!(invoice.account_name, "MB");
        assert_eq!(invoice.currency, "VND");
        assert_eq!(invoice.amount_minor, -85_000);
        assert_eq!(invoice.base_amount_minor, -85_000);
        assert_eq!(invoice.vat_minor, None);
        assert_eq!(invoice.scope, None);
        assert_eq!(invoice.business_party.as_deref(), Some("MOTA CAFE"));
        assert_eq!(invoice.invoice_number.as_deref(), Some("111800005"));
        assert!(invoice.has_receipt_image);
        let stored = invoice.details.as_ref().expect("receipt details kept");
        assert_eq!(stored, &details);
        assert_eq!(stored.items[0].name, "Cà phê sữa");
        assert_eq!(stored.items[0].amount_minor, Some(50_000));
        assert_eq!(stored.source.as_deref(), Some("OCR vi-VN"));
        assert!(
            week.transactions
                .iter()
                .filter(|row| row.id != txn.id)
                .all(|row| !row.has_receipt_image && row.details.is_none())
        );
        let dates: Vec<&str> = week
            .transactions
            .iter()
            .map(|row| row.occurred_date.as_str())
            .collect();
        assert!(dates.windows(2).all(|pair| pair[0] <= pair[1]), "{dates:?}");

        let month =
            source_flow_report(db.conn(), ledger, FlowPeriodKind::Month, "2026-12-15", 0).unwrap();
        assert_eq!(month.transactions.len(), month.transaction_count as usize);
        let month_invoice = month
            .transactions
            .iter()
            .find(|row| row.id == txn.id)
            .expect("receipt row in monthly detail list");
        assert_eq!(month_invoice.details, Some(details));
        assert!(month_invoice.has_receipt_image);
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
        // The pending -999.000 row is dated before the checkpoint, so it is
        // offered as the first explanation for the drift.
        assert_eq!(drift[0].pending_rows.len(), 1);
        assert_eq!(drift[0].pending_rows[0].amount_minor, -999_000);
        assert_eq!(drift[0].pending_rows[0].occurred_date, "2026-12-06");
        assert_eq!(drift[0].pending_sum_minor, -999_000);
        assert!(drift[0].gaps.is_empty());
    }

    #[test]
    fn checkpoint_drift_lists_statement_chain_gaps() {
        use xu_domain::transaction::Source;

        let (db, ledger, _) = fixture();
        // Separate account so the fixture's manual rows do not interfere.
        let card = db
            .create_account(
                ledger,
                NewAccount {
                    name: "Thẻ tín dụng".into(),
                    account_type: AccountType::CreditCard,
                    currency: "VND".into(),
                    opening_balance_minor: 1_000_000,
                    opening_date: "2026-12-01".into(),
                    institution: None,
                    last4: None,
                },
            )
            .unwrap();
        let batch = db
            .create_import_batch(
                ledger,
                xu_storage::NewImportBatch {
                    account_id: card.id,
                    source: "import".into(),
                    file_name: Some("sao-ke.csv".into()),
                    file_hash: "hash".into(),
                    profile_id: None,
                },
            )
            .unwrap();
        for (fingerprint, amount, balance, date) in [
            ("f1", 10_000_000, 10_000_000, "2026-12-01"),
            ("f2", -45_000, 9_955_000, "2026-12-02"),
            // Statement jumps: 9.955.000 - 100.000 = 9.855.000, not 9.800.000.
            ("f3", -100_000, 9_800_000, "2026-12-04"),
            ("f4", 200_000, 10_000_000, "2026-12-05"),
            // A later pending imported row must not leak into an older checkpoint.
            ("f5", -50_000, 9_950_000, "2026-12-06"),
        ] {
            let mut new = NewTransaction::new(card.id, amount)
                .occurred_date(date)
                .source(Source::Import)
                .import_batch(batch)
                .import_fingerprint(fingerprint)
                .balance_after(balance);
            if fingerprint != "f5" {
                new = new.status(Status::Confirmed);
            }
            db.create_transaction(ledger, new).unwrap();
        }
        // Pending manual row dated after the checkpoint is not suggested either.
        db.create_transaction(
            ledger,
            NewTransaction::new(card.id, -77_000)
                .occurred_date("2026-12-08")
                .status(Status::Pending),
        )
        .unwrap();

        db.insert_checkpoint(
            ledger,
            xu_storage::NewCheckpoint {
                account_id: card.id,
                as_of: "2026-12-05".into(),
                balance_minor: 10_000_000,
                currency: "VND".into(),
                source: "statement".into(),
                import_batch_id: None,
            },
        )
        .unwrap();
        let drift = checkpoint_drift(db.conn(), ledger).unwrap();
        let row = drift
            .iter()
            .find(|item| item.account_id == card.id)
            .unwrap();
        // Opening 1.000.000 + 10.000.000 - 45.000 - 100.000 + 200.000.
        assert_eq!(row.computed_minor, 11_055_000);
        assert_eq!(row.delta_minor, 1_055_000);
        assert!(row.pending_rows.is_empty());
        assert_eq!(row.gaps.len(), 1);
        assert_eq!(row.gaps[0].from_date, "2026-12-02");
        assert_eq!(row.gaps[0].to_date, "2026-12-04");
        assert_eq!(row.gaps[0].from_balance_minor, 9_955_000);
        assert_eq!(row.gaps[0].to_balance_minor, 9_800_000);
        assert_eq!(row.gaps[0].missing_minor, -55_000);
    }

    #[test]
    fn checkpoint_drift_uses_balance_as_of_checkpoint_date() {
        let (db, ledger, account) = fixture();
        // Fixture: opening 1.000.000 plus confirmed rows on 30/11 (-55.000),
        // 02/12 (-45.000), 03/12 (-100.000), 05/12 (+10.000.000). As of 03/12
        // the app balance is 800.000; the 05/12 salary must not count.
        db.insert_checkpoint(
            ledger,
            xu_storage::NewCheckpoint {
                account_id: account,
                as_of: "2026-12-03".into(),
                balance_minor: 800_000,
                currency: "VND".into(),
                source: "statement".into(),
                import_batch_id: None,
            },
        )
        .unwrap();
        let drift = checkpoint_drift(db.conn(), ledger).unwrap();
        assert_eq!(drift.len(), 1);
        assert_eq!(drift[0].computed_minor, 800_000);
        assert_eq!(drift[0].delta_minor, 0);
        assert_eq!(drift[0].currency, "VND");

        // A later confirmed transaction (e.g. next month) does not change the
        // old checkpoint's drift until a newer checkpoint is recorded.
        db.create_transaction(
            ledger,
            NewTransaction::new(account, -20_000)
                .occurred_date("2026-12-10")
                .status(Status::Confirmed),
        )
        .unwrap();
        let drift = checkpoint_drift(db.conn(), ledger).unwrap();
        assert_eq!(drift[0].computed_minor, 800_000);
        assert_eq!(drift[0].delta_minor, 0);
    }

    #[test]
    fn personal_business_split_and_accountant_report() {
        use xu_domain::transaction::ExpenseScope;

        let (db, ledger, account) = fixture();
        let food = db.find_category(ledger, "Ăn uống").unwrap().unwrap();
        let equipment = db
            .find_category(ledger, "Thiết bị, dụng cụ")
            .unwrap()
            .unwrap();
        assert_eq!(equipment.scope.as_deref(), Some("business"));

        // Existing fixture rows are unclassified (scope NULL).
        let personal = db
            .create_transaction(
                ledger,
                NewTransaction::new(account, -5_000_000)
                    .occurred_date("2026-12-08")
                    .status(Status::Confirmed)
                    .scope(ExpenseScope::Personal)
                    .category(food.id),
            )
            .unwrap();
        let business = db
            .create_transaction(
                ledger,
                NewTransaction::new(account, -2_000_000)
                    .occurred_date("2026-12-09")
                    .status(Status::Confirmed)
                    .scope(ExpenseScope::Business)
                    .category(equipment.id)
                    .business_party("Công ty TNHH ABC")
                    .invoice_number("HD-001")
                    .vat_minor(181_818)
                    .reimbursable(true),
            )
            .unwrap();
        // Pending business rows must stay out of both report and totals.
        db.create_transaction(
            ledger,
            NewTransaction::new(account, -9_000_000)
                .occurred_date("2026-12-10")
                .scope(ExpenseScope::Business),
        )
        .unwrap();

        let split = scope_split(db.conn(), ledger, "2026-12-01", "2026-12-31").unwrap();
        assert_eq!(split.personal_expense_minor, 5_000_000);
        assert_eq!(split.business_expense_minor, 2_000_000);
        assert_eq!(split.unclassified_expense_minor, 145_000);

        let series = monthly_scope_series(db.conn(), ledger, "2026-12-01", "2026-12-31").unwrap();
        assert_eq!(
            series,
            vec![MonthlyScopePoint {
                month: "2026-12".into(),
                personal_expense_minor: 5_000_000,
                business_expense_minor: 2_000_000,
                unclassified_expense_minor: 145_000,
                income_minor: 10_000_000,
            }]
        );

        let report = business_report(db.conn(), ledger, "2026-12-01", "2026-12-31").unwrap();
        assert_eq!(report.row_count, 1);
        assert_eq!(report.total_minor, 2_000_000);
        assert_eq!(report.vat_minor, 181_818);
        assert_eq!(report.reimbursable_minor, 2_000_000);
        assert_eq!(
            report.rows[0].category_name.as_deref(),
            Some("Thiết bị, dụng cụ")
        );
        assert_eq!(report.reported_count, 0);

        let csv = business_report_csv(&report);
        assert!(csv.starts_with('\u{feff}'));
        assert!(csv.contains("Công ty TNHH ABC,HD-001,VND,2000000,,1818182,181818,2000000"));
        assert!(csv.contains("TỔNG CỘNG"));

        assert_eq!(
            db.mark_business_reported(ledger, "2026-12-01", "2026-12-31")
                .unwrap(),
            1
        );
        let reported = business_report(db.conn(), ledger, "2026-12-01", "2026-12-31").unwrap();
        assert_eq!(reported.reported_count, 1);

        db.set_transaction_scope(personal.id, Some(ExpenseScope::Business))
            .unwrap();
        let split = scope_split(db.conn(), ledger, "2026-12-01", "2026-12-31").unwrap();
        assert_eq!(split.personal_expense_minor, 0);
        assert_eq!(split.business_expense_minor, 7_000_000);

        let moved = db.get_transaction(business.id).unwrap().unwrap();
        assert_eq!(moved.scope, Some(ExpenseScope::Business));
    }

    #[test]
    fn foreign_currency_rolls_up_to_vnd_in_reports_and_stays_original_on_foreign_account() {
        use xu_domain::transaction::ExpenseScope;

        let (db, ledger, _) = fixture();
        let food = db.find_category(ledger, "Ăn uống").unwrap().unwrap();
        let equipment = db
            .find_category(ledger, "Thiết bị, dụng cụ")
            .unwrap()
            .unwrap();
        let card = db
            .create_account(
                ledger,
                NewAccount::new("Visa VND", AccountType::CreditCard, "VND"),
            )
            .unwrap();
        let usd_wallet = db
            .create_account(
                ledger,
                NewAccount {
                    name: "USD wallet".into(),
                    account_type: AccountType::Bank,
                    currency: "USD".into(),
                    opening_balance_minor: 100_000,
                    opening_date: "2026-12-01".into(),
                    institution: None,
                    last4: None,
                },
            )
            .unwrap();

        // $10.00 business expense on the VND card at 25.400 VND/USD, VAT $5.00.
        let usd = db
            .create_transaction(
                ledger,
                NewTransaction::new(card.id, -1_000)
                    .currency("USD")
                    .fx_rate(25_400, 1)
                    .occurred_date("2026-12-09")
                    .status(Status::Confirmed)
                    .scope(ExpenseScope::Business)
                    .category(equipment.id)
                    .business_party("AWS")
                    .invoice_number("INV-9")
                    .vat_minor(500)
                    .reimbursable(true),
            )
            .unwrap();
        assert_eq!(usd.base_amount_minor, -254_000);
        // Personal USD spending on a foreign-currency account.
        let usd_personal = db
            .create_transaction(
                ledger,
                NewTransaction::new(usd_wallet.id, -2_000)
                    .fx_rate(25_400, 1)
                    .occurred_date("2026-12-10")
                    .status(Status::Confirmed)
                    .scope(ExpenseScope::Personal)
                    .category(food.id),
            )
            .unwrap();
        assert_eq!(usd_personal.base_amount_minor, -508_000);
        // CNY expense on the VND card: ¥100.00 at 3.512 VND/CNY.
        db.create_transaction(
            ledger,
            NewTransaction::new(card.id, -10_000)
                .currency("CNY")
                .fx_rate(3_512, 1)
                .occurred_date("2026-12-11")
                .status(Status::Confirmed)
                .scope(ExpenseScope::Business)
                .category(equipment.id),
        )
        .unwrap();

        // Account balances stay in account currency.
        let balances = account_balances(db.conn(), ledger).unwrap();
        let card_bal = balances.iter().find(|b| b.account_id == card.id).unwrap();
        assert_eq!(card_bal.balance_minor, -254_000 - 351_200);
        let usd_bal = balances
            .iter()
            .find(|b| b.account_id == usd_wallet.id)
            .unwrap();
        assert_eq!(usd_bal.balance_minor, 98_000);
        assert_eq!(
            net_worth(db.conn(), ledger).unwrap(),
            vec![
                ("USD".to_string(), 98_000),
                ("VND".to_string(), 10_800_000 - 605_200),
            ]
        );

        // Spending reports use the converted VND base.
        let flow = cashflow(db.conn(), ledger, "2026-12-01", "2026-12-31").unwrap();
        assert_eq!(flow.expense_minor, 145_000 + 254_000 + 508_000 + 351_200);
        let split = scope_split(db.conn(), ledger, "2026-12-09", "2026-12-11").unwrap();
        assert_eq!(split.personal_expense_minor, 508_000);
        assert_eq!(split.business_expense_minor, 254_000 + 351_200);
        assert_eq!(split.unclassified_expense_minor, 0);
        let top = top_categories(db.conn(), ledger, "2026-12-09", "2026-12-11", 5).unwrap();
        let equip = top
            .iter()
            .find(|c| c.category_id == Some(equipment.id))
            .unwrap();
        assert_eq!(equip.total_minor, 254_000 + 351_200);

        let report = business_report(db.conn(), ledger, "2026-12-01", "2026-12-31").unwrap();
        assert_eq!(report.row_count, 2);
        assert_eq!(report.total_minor, 254_000 + 351_200);
        assert_eq!(report.vat_minor, 127_000);
        assert_eq!(report.reimbursable_minor, 254_000);
        let usd_row = report.rows.iter().find(|r| r.currency == "USD").unwrap();
        assert_eq!(usd_row.amount_minor, -1_000);
        assert_eq!(usd_row.vat_minor, 500);
        assert_eq!(usd_row.vat_base_minor, 127_000);
        assert_eq!(usd_row.base_amount_minor, -254_000);
        let cny_row = report.rows.iter().find(|r| r.currency == "CNY").unwrap();
        assert_eq!(cny_row.amount_minor, -10_000);
        assert_eq!(cny_row.base_amount_minor, -351_200);
        assert_eq!(cny_row.vat_base_minor, 0);

        let csv = business_report_csv(&report);
        assert!(csv.contains("AWS,INV-9,USD,10.00,25400,127000,127000,254000"));
        assert!(csv.contains("CNY,100.00,3512,351200,0,351200"));
        assert!(csv.contains(",605200,"));

        // Drift on a foreign account is compared in USD, not converted VND.
        db.insert_checkpoint(
            ledger,
            xu_storage::NewCheckpoint {
                account_id: usd_wallet.id,
                as_of: "2026-12-10".into(),
                balance_minor: 98_000,
                currency: "USD".into(),
                source: "statement".into(),
                import_batch_id: None,
            },
        )
        .unwrap();
        let drift = checkpoint_drift(db.conn(), ledger).unwrap();
        let usd_drift = drift
            .iter()
            .find(|d| d.account_id == usd_wallet.id)
            .unwrap();
        assert_eq!(usd_drift.computed_minor, 98_000);
        assert_eq!(usd_drift.delta_minor, 0);
    }

    #[test]
    fn budget_progress_counts_children_and_forecasts_recurring() {
        let (db, ledger, account) = fixture();
        let food = db.find_category(ledger, "Ăn uống").unwrap().unwrap();
        let market = db.find_category(ledger, "Đi chợ").unwrap().unwrap();
        assert_eq!(
            market.parent_id,
            Some(food.id),
            "Đi chợ is a child of Ăn uống"
        );
        // Child-category expense counts toward the parent budget.
        db.create_transaction(
            ledger,
            NewTransaction::new(account, -100_000)
                .category(market.id)
                .occurred_date("2026-12-10")
                .status(Status::Confirmed),
        )
        .unwrap();
        // Active recurring bill still due later this month.
        db.create_recurring(
            ledger,
            xu_storage::NewRecurring {
                name: "Internet".into(),
                account_id: account,
                category_id: Some(food.id),
                amount_minor: -220_000,
                rrule: "FREQ=MONTHLY".into(),
                next_due: "2026-12-20".into(),
            },
        )
        .unwrap();
        // A second rule on another category with next_due already past: it is
        // not projected again (only occurrences after today are forecast).
        db.create_account(ledger, NewAccount::new("MoMo", AccountType::Ewallet, "VND"))
            .unwrap();
        let momo = db
            .list_accounts(ledger, false)
            .unwrap()
            .into_iter()
            .find(|a| a.name == "MoMo")
            .unwrap();
        db.create_recurring(
            ledger,
            xu_storage::NewRecurring {
                name: "Điện thoại".into(),
                account_id: momo.id,
                category_id: None,
                amount_minor: -50_000,
                rrule: "FREQ=MONTHLY".into(),
                next_due: "2026-12-05".into(),
            },
        )
        .unwrap();

        let food_budget = db
            .create_budget(
                ledger,
                xu_storage::NewBudget {
                    category_id: Some(food.id),
                    period: "monthly".into(),
                    start_date: "2026-12-01".into(),
                    limit_minor: 200_000,
                    currency: "VND".into(),
                    rollover: false,
                },
            )
            .unwrap();
        db.create_budget(
            ledger,
            xu_storage::NewBudget {
                category_id: None,
                period: "monthly".into(),
                start_date: "2026-12-01".into(),
                limit_minor: 300_000,
                currency: "VND".into(),
                rollover: true,
            },
        )
        .unwrap();
        // Old and future budgets must be ignored for December 2026.
        db.create_budget(
            ledger,
            xu_storage::NewBudget {
                category_id: Some(food.id),
                period: "monthly".into(),
                start_date: "2026-10-01".into(),
                limit_minor: 9_999_999,
                currency: "VND".into(),
                rollover: false,
            },
        )
        .unwrap();
        db.create_budget(
            ledger,
            xu_storage::NewBudget {
                category_id: Some(market.id),
                period: "monthly".into(),
                start_date: "2027-01-01".into(),
                limit_minor: 111_000,
                currency: "VND".into(),
                rollover: false,
            },
        )
        .unwrap();

        let progress = budget_progress(db.conn(), ledger, "2026-12", "2026-12-15").unwrap();
        assert_eq!(progress.len(), 2);
        // Total budget first.
        let total = &progress[0];
        assert_eq!(total.category_id, None);
        assert_eq!(total.category_name, "Tổng chi tiêu");
        assert_eq!(total.limit_minor, 300_000);
        // Dec expenses: 45k + 100k (Ăn uống) + 100k (Đi chợ); pending and Nov excluded.
        assert_eq!(total.spent_minor, 245_000);
        assert_eq!(total.remaining_minor, 55_000);
        assert_eq!(total.percent, 82);
        assert!(!total.over_budget);
        // Recurring forecast after 2026-12-15: Internet 220k on Dec 20; the
        // phone rule's next_due (Dec 5) is already past so it is not projected.
        assert_eq!(total.recurring_forecast_minor, 220_000);
        assert_eq!(total.projected_minor, 465_000);
        assert!(total.rollover);
        // Breakdown: Ăn uống 145k, Đi chợ 100k (children kept separate).
        assert_eq!(total.by_category.len(), 2);
        assert_eq!(total.by_category[0].category_id, Some(food.id));
        assert_eq!(total.by_category[0].spent_minor, 145_000);
        assert_eq!(total.by_category[1].category_id, Some(market.id));
        assert_eq!(total.by_category[1].spent_minor, 100_000);

        let food_progress = &progress[1];
        assert_eq!(food_progress.budget_id, food_budget.id);
        assert_eq!(food_progress.category_id, Some(food.id));
        assert_eq!(food_progress.limit_minor, 200_000);
        assert_eq!(food_progress.spent_minor, 245_000);
        assert_eq!(food_progress.remaining_minor, -45_000);
        assert_eq!(food_progress.percent, 123);
        assert!(food_progress.over_budget);
        assert_eq!(food_progress.recurring_forecast_minor, 220_000);
        assert_eq!(food_progress.projected_minor, 465_000);

        // Past month: only the older food budget (from October) applies; the
        // unclassified November expense is outside its scope and nothing is
        // forecast for a month that already ended.
        let november = budget_progress(db.conn(), ledger, "2026-11", "2026-12-15").unwrap();
        assert_eq!(november.len(), 1);
        assert_eq!(november[0].category_id, Some(food.id));
        assert_eq!(november[0].limit_minor, 9_999_999);
        assert_eq!(november[0].spent_minor, 0);
        assert_eq!(november[0].recurring_forecast_minor, 0);
        // No budgets in a month before any start_date.
        assert!(
            budget_progress(db.conn(), ledger, "2026-09", "2026-12-15")
                .unwrap()
                .is_empty()
        );
        assert!(budget_progress(db.conn(), ledger, "bad", "2026-12-15").is_err());
    }

    #[test]
    fn source_flow_csv_lists_each_transaction_and_totals() {
        let (db, ledger, _) = fixture();
        let report =
            source_flow_report(db.conn(), ledger, FlowPeriodKind::Month, "2026-12-15", 1).unwrap();
        let csv = source_flow_csv(&report);
        assert!(csv.starts_with('\u{feff}'));
        let lines: Vec<&str> = csv
            .trim_start_matches('\u{feff}')
            .split("\r\n")
            .filter(|l| !l.is_empty())
            .collect();
        assert_eq!(lines.len(), 5, "header + 3 transactions + totals: {csv}");
        assert!(lines[0].contains("Ngày,Diễn giải,Danh mục,Tài khoản"));
        assert!(lines[1].starts_with("02/12/2026,"));
        assert!(lines[1].contains(",Ăn uống,"));
        assert!(lines[1].contains(",,VND,"));
        assert!(lines[1].ends_with(",,45000,,,"), "{}", lines[1]);
        let salary = lines.iter().find(|l| l.contains("10000000")).unwrap();
        assert!(salary.contains("02/12/2026") == false);
        assert!(
            lines
                .iter()
                .any(|l| l.contains("45000") && l.contains("Ăn uống"))
        );
        assert!(
            lines
                .iter()
                .any(|l| l.contains("100000") && l.contains("Ăn uống"))
        );
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("05/12/2026") && l.contains(",10000000,,"))
        );
        let totals = lines.last().unwrap();
        assert!(totals.starts_with("TỔNG CỘNG,"));
        assert!(totals.contains(",10000000,145000,0,,"), "{totals}");
        assert!(!csv.contains("999000"));
        assert!(!csv.contains("55000"));
    }
}
