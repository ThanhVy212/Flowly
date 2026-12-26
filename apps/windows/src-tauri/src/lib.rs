//! Tauri 2 backend for the Xu desktop UI.
//!
//! The UI is a thin layer: every command maps to the same core crates used by
//! the `xu` CLI, so behaviour (dedup, op-log, backup) stays identical.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Mutex;

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use tauri::State;
use uuid::Uuid;

use xu_analytics::{
    FlowPeriodKind, account_balances, business_report, business_report_csv, cashflow,
    checkpoint_drift, monthly_scope_series, net_worth, pending_summary, scope_split,
    source_flow_report, top_categories,
};
use xu_categorize::{RuleInput, build_default_rules, matching_rule};
use xu_domain::account::AccountType;
use xu_domain::money::{Currency, parse_rate_fraction};
use xu_domain::timeutil::{date_to_string, now_local_date_string, parse_date};
use xu_domain::transaction::{DetailField, ExpenseScope, Status, TransactionDetails};
use xu_ingest::amount::parse_amount_minor;
use xu_ingest::notification::parse_notification as parse_bank_notification;
use xu_ingest::service::Ingestor;
use xu_ingest::statement::{AmountConvention, ColumnMap, StatementProfile, read_statement_file};
use xu_storage::{
    Db, Ledger, NewAccount, NewCheckpoint, NewTransaction, TxnQuery, meta_get, meta_set,
};

const KEY_ENV: &str = "XU_DB_KEY";
const BACKUP_PASSWORD_MIN: usize = 12;
/// `app_meta` key holding the week key (`week-YYYY-MM-DD`) of the latest
/// Saturday weekly report the user already acknowledged.
const WEEKLY_REPORT_ACK_KEY: &str = "weekly_report_ack";

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

struct Backend {
    db: Db,
    ledger: Ledger,
    path: PathBuf,
}

struct AppState {
    backend: Mutex<Option<Backend>>,
    startup_error: Option<String>,
}

impl AppState {
    fn new() -> Self {
        match open_backend() {
            Ok(backend) => Self {
                backend: Mutex::new(Some(backend)),
                startup_error: None,
            },
            Err(error) => Self {
                backend: Mutex::new(None),
                startup_error: Some(format!("{error:#}")),
            },
        }
    }
}

fn with_db<T>(
    state: &State<'_, AppState>,
    action: impl FnOnce(&Db, &Ledger, &Path) -> Result<T>,
) -> std::result::Result<T, String> {
    let guard = state
        .backend
        .lock()
        .map_err(|_| "trạng thái DB bị khoá (poisoned)".to_string())?;
    let backend = guard.as_ref().ok_or_else(|| {
        state
            .startup_error
            .clone()
            .unwrap_or_else(|| "chưa mở được cơ sở dữ liệu".to_string())
    })?;
    action(&backend.db, &backend.ledger, &backend.path).map_err(|error| format!("{error:#}"))
}

// ---------------------------------------------------------------------------
// Database / key handling (same layout as the CLI)
// ---------------------------------------------------------------------------

fn default_db_path() -> Result<PathBuf> {
    if let Ok(path) = std::env::var("XU_DB") {
        return Ok(PathBuf::from(path));
    }
    let base = dirs::data_dir().ok_or_else(|| anyhow!("không xác định được thư mục dữ liệu"))?;
    Ok(base.join("xu").join("xu.db"))
}

fn key_file(db_path: &Path) -> PathBuf {
    // Must match `apps/cli`: `xu.db` -> `xu.key`.
    db_path.with_extension("key")
}

fn validate_key(key: &str) -> Result<String> {
    if key.len() != xu_storage::KEY_HEX_LEN || !key.chars().all(|c| c.is_ascii_hexdigit()) {
        bail!(
            "khoá DB phải là {} ký tự hex (XU_DB_KEY hoặc file .key)",
            xu_storage::KEY_HEX_LEN
        );
    }
    Ok(key.to_ascii_lowercase())
}

fn load_or_create_key(db_path: &Path) -> Result<String> {
    if let Ok(key) = std::env::var(KEY_ENV) {
        return validate_key(key.trim());
    }
    let path = key_file(db_path);
    match fs::read_to_string(&path) {
        Ok(text) => validate_key(text.trim()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if db_path.exists() && fs::metadata(db_path).map(|m| m.len()).unwrap_or(0) > 0 {
                bail!(
                    "có DB nhưng thiếu khoá {}. Không tự tạo khoá mới vì sẽ không mở được dữ liệu cũ.",
                    path.display()
                );
            }
            let key = xu_storage::generate_key_hex();
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                fs::create_dir_all(parent)?;
            }
            fs::write(&path, &key)?;
            Ok(key)
        }
        Err(error) => Err(error.into()),
    }
}

fn open_backend() -> Result<Backend> {
    let db_path = default_db_path()?;
    if let Some(parent) = db_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let key = load_or_create_key(&db_path)?;
    let db = Db::open(&db_path, &key)?;
    let ledger = db
        .default_ledger()?
        .ok_or_else(|| anyhow!("DB chưa có ledger mặc định"))?;
    Ok(Backend {
        db,
        ledger,
        path: db_path,
    })
}

// ---------------------------------------------------------------------------
// DTOs
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AccountDto {
    id: String,
    name: String,
    account_type: String,
    currency: String,
    opening_minor: i64,
    balance_minor: i64,
    pending_count: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DriftPendingDto {
    id: String,
    occurred_date: String,
    note: Option<String>,
    amount_minor: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatementGapDto {
    from_date: String,
    to_date: String,
    from_balance_minor: i64,
    to_balance_minor: i64,
    missing_minor: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CheckpointDriftDto {
    account_id: String,
    name: String,
    currency: String,
    as_of: String,
    checkpoint_minor: i64,
    computed_minor: i64,
    delta_minor: i64,
    pending_rows: Vec<DriftPendingDto>,
    pending_sum_minor: i64,
    gaps: Vec<StatementGapDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TxnDto {
    id: String,
    account_id: String,
    account_name: String,
    currency: String,
    amount_minor: i64,
    base_amount_minor: i64,
    fx_rate_num: Option<i64>,
    fx_rate_den: Option<i64>,
    occurred_date: String,
    note: Option<String>,
    /// Structured details logged from receipt / notification / statement.
    details: Option<TransactionDetails>,
    status: String,
    category: Option<String>,
    scope: Option<String>,
    business_party: Option<String>,
    invoice_number: Option<String>,
    vat_minor: Option<i64>,
    reimbursable: bool,
    reported_at: Option<String>,
    flag: Option<String>,
    /// True when a compressed receipt image is stored for this transaction.
    has_receipt_image: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReceiptImageInfoDto {
    width: i64,
    height: i64,
    byte_size: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CategoryDto {
    id: String,
    name: String,
    kind: String,
    parent_id: Option<String>,
    scope: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusDto {
    db_path: String,
    ledger_name: String,
    device_id: String,
    cipher: Option<String>,
    schema_version: i64,
    pending_count: i64,
    backup_stale: bool,
    last_backup_at: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TotalsDto {
    currency: String,
    balance_minor: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CashflowDto {
    currency: String,
    income_minor: i64,
    expense_minor: i64,
    net_minor: i64,
    transaction_count: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TopCategoryDto {
    name: String,
    total_minor: i64,
    transaction_count: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SummaryDto {
    accounts: Vec<AccountDto>,
    totals: Vec<TotalsDto>,
    cashflow: CashflowDto,
    top: Vec<TopCategoryDto>,
    split: ScopeSplitDto,
    pending_count: i64,
    from: String,
    to: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ScopeSplitDto {
    currency: String,
    personal_income_minor: i64,
    personal_expense_minor: i64,
    business_income_minor: i64,
    business_expense_minor: i64,
    unclassified_expense_minor: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MonthlyScopePointDto {
    month: String,
    personal_expense_minor: i64,
    business_expense_minor: i64,
    unclassified_expense_minor: i64,
    income_minor: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct YearComparisonDto {
    year: i32,
    currency: String,
    current: Vec<MonthlyScopePointDto>,
    previous: Vec<MonthlyScopePointDto>,
    current_personal_minor: i64,
    previous_personal_minor: i64,
    current_business_minor: i64,
    previous_business_minor: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BusinessRowDto {
    id: String,
    occurred_date: String,
    note: Option<String>,
    details: Option<TransactionDetails>,
    category_name: Option<String>,
    account_name: String,
    business_party: Option<String>,
    invoice_number: Option<String>,
    vat_minor: i64,
    vat_base_minor: i64,
    currency: String,
    amount_minor: i64,
    base_amount_minor: i64,
    fx_rate_num: Option<i64>,
    fx_rate_den: Option<i64>,
    reimbursable: bool,
    reported_at: Option<String>,
    has_receipt_image: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FxRateDto {
    rate_num: i64,
    rate_den: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BusinessReportDto {
    month: String,
    currency: String,
    from: String,
    to: String,
    rows: Vec<BusinessRowDto>,
    row_count: i64,
    total_minor: i64,
    vat_minor: i64,
    reimbursable_minor: i64,
    reported_count: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WeeklyReportReminderDto {
    week_key: String,
    week_label: String,
    week_from: String,
    week_to: String,
    /// Saturday on which this week's report became due.
    report_date: String,
    today: String,
    is_saturday: bool,
    /// True while the user has not acknowledged this week's report yet.
    pending: bool,
    acknowledged: bool,
    currency: String,
    inflow_minor: i64,
    outflow_minor: i64,
    net_minor: i64,
    transaction_count: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PreviewRowDto {
    line: usize,
    occurred_date: String,
    amount_minor: i64,
    description: String,
    /// Every non-empty original statement cell with its column header.
    fields: Vec<DetailField>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RowErrorDto {
    line: usize,
    message: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportPreviewDto {
    rows: Vec<PreviewRowDto>,
    errors: Vec<RowErrorDto>,
    detected_encoding: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportReportDto {
    batch_id: String,
    inserted: usize,
    skipped_duplicates: usize,
    failed: usize,
    detected_encoding: String,
    row_errors: Vec<RowErrorDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatementHeadDto {
    format: String,
    delimiter: Option<String>,
    rows: Vec<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveProfileInput {
    #[serde(default)]
    path: String,
    bank: String,
    #[serde(default)]
    delimiter: Option<String>,
    #[serde(default)]
    skip_rows: usize,
    amount_convention: AmountConvention,
    date: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    amount: Option<String>,
    #[serde(default)]
    debit: Option<String>,
    #[serde(default)]
    credit: Option<String>,
    #[serde(default)]
    balance: Option<String>,
    #[serde(default)]
    reference: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BackupInfoDto {
    created_at: String,
    transaction_count: i64,
    pending_count: i64,
    totals_minor: Vec<(String, i64)>,
}

// ---------------------------------------------------------------------------
// Mapping helpers
// ---------------------------------------------------------------------------

fn account_dtos(db: &Db, ledger_id: Uuid) -> Result<Vec<AccountDto>> {
    let accounts = db.list_accounts(ledger_id, true)?;
    let balances = account_balances(db.conn(), ledger_id)?;
    let mut out = Vec::with_capacity(balances.len());
    for balance in balances {
        let account_type = accounts
            .iter()
            .find(|account| account.id == balance.account_id)
            .map(|account| account.account_type.as_str().to_string())
            .unwrap_or_else(|| "bank".to_string());
        out.push(AccountDto {
            id: balance.account_id.to_string(),
            name: balance.name,
            account_type,
            currency: balance.currency,
            opening_minor: balance.opening_minor,
            balance_minor: balance.balance_minor,
            pending_count: balance.pending_transactions,
        });
    }
    Ok(out)
}

fn txn_dtos(
    db: &Db,
    ledger_id: Uuid,
    txns: &[xu_domain::transaction::Transaction],
) -> Result<Vec<TxnDto>> {
    let accounts: HashMap<Uuid, String> = db
        .list_accounts(ledger_id, true)?
        .into_iter()
        .map(|account| (account.id, account.name))
        .collect();
    let categories: HashMap<Uuid, String> = db
        .list_categories(ledger_id)?
        .into_iter()
        .map(|category| (category.id, category.name))
        .collect();
    let with_image = db.receipt_image_transaction_ids(ledger_id)?;

    Ok(txns
        .iter()
        .map(|txn| TxnDto {
            id: txn.id.to_string(),
            account_id: txn.account_id.to_string(),
            account_name: accounts
                .get(&txn.account_id)
                .cloned()
                .unwrap_or_else(|| "(tài khoản đã xoá)".to_string()),
            currency: txn.currency.clone(),
            amount_minor: txn.amount_minor,
            base_amount_minor: txn.base_amount_minor,
            fx_rate_num: txn.fx_rate_num,
            fx_rate_den: txn.fx_rate_den,
            occurred_date: txn.occurred_date.clone(),
            note: txn.note.clone(),
            details: txn.details(),
            status: txn.status.as_str().to_string(),
            category: txn.category_id.and_then(|id| categories.get(&id).cloned()),
            scope: txn.scope.map(|scope| scope.as_str().to_string()),
            business_party: txn.business_party.clone(),
            invoice_number: txn.invoice_number.clone(),
            vat_minor: txn.vat_minor,
            reimbursable: txn.reimbursable,
            reported_at: txn.reported_at.clone(),
            flag: match (txn.merged_into_id, txn.suspected_duplicate_of) {
                (Some(_), _) => Some("đã gộp".to_string()),
                (_, Some(_)) => Some("nghi trùng".to_string()),
                _ => None,
            },
            has_receipt_image: with_image.contains(&txn.id),
        })
        .collect())
}

fn parse_uuid(raw: &str) -> Result<Uuid> {
    Uuid::parse_str(raw).with_context(|| format!("id không hợp lệ: {raw:?}"))
}

/// Accepts `personal`, `business`, `shared`/empty (= shared). Categories use
/// `shared` to mean "dùng cho cả hai"; transactions use `None` for unclassified.
fn parse_scope(raw: &str) -> Result<Option<ExpenseScope>> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "shared" | "none" | "unclassified" => Ok(None),
        "personal" => Ok(Some(ExpenseScope::Personal)),
        "business" => Ok(Some(ExpenseScope::Business)),
        other => bail!("phân loại không hợp lệ: {other}"),
    }
}

/// `(YYYY-MM, first day, last day)`; defaults to the current month.
fn month_bounds(month: Option<&str>) -> Result<(String, String, String)> {
    let label = match month.map(str::trim).filter(|value| !value.is_empty()) {
        Some(label) => label.to_string(),
        None => now_local_date_string()[..7].to_string(),
    };
    let mut parts = label.split('-');
    let year: i32 = parts
        .next()
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| anyhow!("tháng phải có dạng YYYY-MM: {label}"))?;
    let month: u8 = parts
        .next()
        .and_then(|value| value.parse().ok())
        .filter(|month| (1..=12).contains(month))
        .ok_or_else(|| anyhow!("tháng phải có dạng YYYY-MM: {label}"))?;
    if parts.next().is_some() || !(1900..=2200).contains(&year) {
        bail!("tháng phải có dạng YYYY-MM: {label}");
    }
    Ok((
        label.clone(),
        format!("{label}-01"),
        format!("{label}-{:02}", days_in_month(year, month)),
    ))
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

fn account_currency(db: &Db, account_id: Uuid) -> Result<Currency> {
    let account = db
        .get_account(account_id)?
        .ok_or_else(|| anyhow!("không thấy tài khoản {account_id}"))?;
    Ok(Currency::new(&account.currency)?)
}

fn load_profile(path: &str) -> Result<StatementProfile> {
    let text =
        fs::read_to_string(path).with_context(|| format!("không đọc được profile {path}"))?;
    toml::from_str(&text).with_context(|| format!("profile TOML lỗi: {path}"))
}

fn auto_categorize(db: &Db, ledger_id: Uuid) -> Result<usize> {
    let rules = build_default_rules(|name| {
        db.find_category(ledger_id, name)
            .ok()
            .flatten()
            .map(|category| category.id)
    });
    if rules.is_empty() {
        return Ok(0);
    }
    let txns = db.query_transactions(
        ledger_id,
        &TxnQuery {
            limit: 100_000,
            ..Default::default()
        },
    )?;
    let mut applied = 0;
    for txn in txns {
        if txn.category_id.is_some() || txn.amount_minor >= 0 {
            continue;
        }
        let input = RuleInput::new(txn.note.as_deref().unwrap_or(""), txn.amount_minor);
        if let Some(rule) = matching_rule(&rules, &input) {
            db.set_transaction_category(txn.id, rule.category_id)?;
            applied += 1;
        }
    }
    Ok(applied)
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
fn status(state: State<'_, AppState>) -> std::result::Result<StatusDto, String> {
    with_db(&state, |db, ledger, _| {
        let pending_count = pending_summary(db.conn(), ledger.id)?;
        let cipher = db.cipher_version()?;
        let last_backup_at: Option<String> = db
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = 'last_backup_at'",
                [],
                |row| row.get(0),
            )
            .ok();
        Ok(StatusDto {
            db_path: default_db_path()?.display().to_string(),
            ledger_name: ledger.name.clone(),
            device_id: db.device_id().to_string(),
            cipher,
            schema_version: db.schema_version()?,
            pending_count,
            backup_stale: xu_backup::backup_is_stale(db, 7)?,
            last_backup_at,
        })
    })
}

#[tauri::command]
fn list_accounts(state: State<'_, AppState>) -> std::result::Result<Vec<AccountDto>, String> {
    with_db(&state, |db, ledger, _| account_dtos(db, ledger.id))
}

#[tauri::command]
fn list_categories(state: State<'_, AppState>) -> std::result::Result<Vec<CategoryDto>, String> {
    with_db(&state, |db, ledger, _| {
        Ok(db
            .list_categories(ledger.id)?
            .into_iter()
            .map(|category| CategoryDto {
                id: category.id.to_string(),
                name: category.name,
                kind: category.kind,
                parent_id: category.parent_id.map(|id| id.to_string()),
                scope: category.scope,
            })
            .collect())
    })
}

#[tauri::command]
fn add_account(
    state: State<'_, AppState>,
    name: String,
    account_type: String,
    currency: String,
    opening_balance: String,
    institution: Option<String>,
    last4: Option<String>,
) -> std::result::Result<AccountDto, String> {
    with_db(&state, |db, ledger, _| {
        let name = name.trim();
        if name.is_empty() {
            bail!("tên tài khoản không được rỗng");
        }
        let account_type = AccountType::from_str(account_type.trim())
            .map_err(|_| anyhow!("loại tài khoản không hợp lệ: {account_type}"))?;
        let currency_code = Currency::new(&currency)?;
        let opening_minor = parse_amount_minor(opening_balance.trim(), &currency_code)
            .ok_or_else(|| anyhow!("không đọc được số dư đầu kỳ: {opening_balance}"))?;
        let account = db.create_account(
            ledger.id,
            NewAccount {
                name: name.to_string(),
                account_type,
                currency: currency_code.code().to_string(),
                opening_balance_minor: opening_minor,
                opening_date: now_local_date_string(),
                institution,
                last4: last4.filter(|value| !value.trim().is_empty()),
            },
        )?;
        Ok(AccountDto {
            id: account.id.to_string(),
            name: account.name,
            account_type: account.account_type.as_str().to_string(),
            currency: account.currency,
            opening_minor,
            balance_minor: opening_minor,
            pending_count: 0,
        })
    })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn add_transaction(
    state: State<'_, AppState>,
    account_id: String,
    amount: String,
    date: String,
    note: Option<String>,
    category_id: Option<String>,
    scope: Option<String>,
    business_party: Option<String>,
    invoice_number: Option<String>,
    vat: Option<String>,
    reimbursable: bool,
    confirm: bool,
    currency: Option<String>,
    fx_rate: Option<String>,
    details: Option<TransactionDetails>,
) -> std::result::Result<TxnDto, String> {
    with_db(&state, |db, ledger, _| {
        let account_id = parse_uuid(&account_id)?;
        let account = db
            .get_account(account_id)?
            .ok_or_else(|| anyhow!("không thấy tài khoản {account_id}"))?;
        let requested_currency = currency
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(account.currency.as_str());
        let currency = Currency::new(requested_currency)?;
        if currency.code() != account.currency && account.currency != Currency::VND {
            bail!(
                "tài khoản {} dùng {} — chỉ tài khoản VND mới nhập được ngoại tệ khác",
                account.name,
                account.currency
            );
        }
        let amount_minor = parse_amount_minor(amount.trim(), &currency)
            .ok_or_else(|| anyhow!("không đọc được số tiền: {amount}"))?;
        if amount_minor == 0 {
            bail!("số tiền phải khác 0");
        }
        let fx_fraction = if currency.code() == Currency::VND {
            None
        } else {
            let raw_rate = fx_rate
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    anyhow!(
                        "cần nhập tỷ giá VND cho 1 {} (ví dụ 25400)",
                        currency.code()
                    )
                })?;
            let (num, den) = parse_rate_fraction(raw_rate).ok_or_else(|| {
                anyhow!("tỷ giá không hợp lệ: {raw_rate} — ví dụ 25400 hoặc 25400,5")
            })?;
            Some((num, den))
        };
        let date = if date.trim().is_empty() {
            now_local_date_string()
        } else {
            date.trim().to_string()
        };
        let mut new = NewTransaction::new(account.id, amount_minor)
            .currency(currency.code().to_string())
            .occurred_date(date.clone())
            .occurred_at(format!("{date}T00:00:00.000000Z"))
            .status(if confirm {
                Status::Confirmed
            } else {
                Status::Pending
            });
        if let Some((num, den)) = fx_fraction {
            new = new.fx_rate(num, den);
        }
        if let Some(note) = note.filter(|value| !value.trim().is_empty()) {
            new = new.note(note.trim().to_string());
        }
        if let Some(category_id) = category_id.filter(|value| !value.is_empty()) {
            let category_id = parse_uuid(&category_id)?;
            new = new.category(category_id);
        }
        if let Some(scope) = scope.as_deref().map(parse_scope).transpose()?.flatten() {
            new = new.scope(scope);
        }
        if let Some(party) = business_party.filter(|value| !value.trim().is_empty()) {
            new = new.business_party(party.trim().to_string());
        }
        if let Some(invoice) = invoice_number.filter(|value| !value.trim().is_empty()) {
            new = new.invoice_number(invoice.trim().to_string());
        }
        if let Some(vat) = vat.filter(|value| !value.trim().is_empty()) {
            let vat_minor = parse_amount_minor(vat.trim(), &currency)
                .ok_or_else(|| anyhow!("không đọc được VAT: {vat}"))?;
            new = new.vat_minor(vat_minor.abs());
        }
        if reimbursable {
            new = new.reimbursable(true);
        }
        if let Some(details) = details.filter(|details| !details.is_empty()) {
            new = new.details(details);
        }
        let txn = db.create_transaction(ledger.id, new)?;
        Ok(txn_dtos(db, ledger.id, &[txn])?.remove(0))
    })
}

#[tauri::command]
fn latest_fx_rate(
    state: State<'_, AppState>,
    base: String,
    quote: Option<String>,
    date: Option<String>,
) -> std::result::Result<Option<FxRateDto>, String> {
    with_db(&state, |db, _, _| {
        let base = Currency::new(&base)?;
        let quote = quote.unwrap_or_else(|| Currency::VND.to_string());
        let quote = Currency::new(&quote)?;
        let as_of = date
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        Ok(db
            .latest_fx_rate(base.code(), quote.code(), as_of)?
            .map(|(rate_num, rate_den)| FxRateDto { rate_num, rate_den }))
    })
}

#[tauri::command]
fn list_transactions(
    state: State<'_, AppState>,
    limit: u32,
) -> std::result::Result<Vec<TxnDto>, String> {
    with_db(&state, |db, ledger, _| {
        let txns = db.query_transactions(
            ledger.id,
            &TxnQuery {
                limit: limit.clamp(1, 500),
                ..Default::default()
            },
        )?;
        txn_dtos(db, ledger.id, &txns)
    })
}

#[tauri::command]
fn list_pending(
    state: State<'_, AppState>,
    limit: u32,
) -> std::result::Result<Vec<TxnDto>, String> {
    with_db(&state, |db, ledger, _| {
        let txns = db.list_pending(ledger.id, limit.clamp(1, 500))?;
        txn_dtos(db, ledger.id, &txns)
    })
}

#[tauri::command]
fn list_unclassified(
    state: State<'_, AppState>,
    limit: u32,
) -> std::result::Result<Vec<TxnDto>, String> {
    with_db(&state, |db, ledger, _| {
        let txns = db.list_confirmed_unclassified(ledger.id, limit.clamp(1, 500))?;
        txn_dtos(db, ledger.id, &txns)
    })
}

#[tauri::command]
fn confirm_transactions(
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> std::result::Result<usize, String> {
    with_db(&state, |db, ledger, _| {
        let ids = ids
            .iter()
            .map(|id| parse_uuid(id))
            .collect::<Result<Vec<_>>>()?;
        if ids.is_empty() {
            bail!("chưa chọn giao dịch nào");
        }
        let confirmed = db.confirm_transactions(&ids)?;
        let _ = ledger;
        Ok(confirmed)
    })
}

#[tauri::command]
fn delete_transaction(state: State<'_, AppState>, id: String) -> std::result::Result<(), String> {
    with_db(&state, |db, _, _| {
        db.soft_delete_transaction(parse_uuid(&id)?)?;
        Ok(())
    })
}

#[tauri::command]
fn set_transaction_category(
    state: State<'_, AppState>,
    id: String,
    category_id: String,
) -> std::result::Result<(), String> {
    with_db(&state, |db, ledger, _| {
        let id = parse_uuid(&id)?;
        let category_id = parse_uuid(&category_id)?;
        if !db
            .list_categories(ledger.id)?
            .iter()
            .any(|category| category.id == category_id)
        {
            bail!("danh mục không thuộc sổ này");
        }
        db.set_transaction_category(id, category_id)?;
        Ok(())
    })
}

#[tauri::command]
fn set_transaction_scope(
    state: State<'_, AppState>,
    id: String,
    scope: String,
) -> std::result::Result<(), String> {
    with_db(&state, |db, _, _| {
        db.set_transaction_scope(parse_uuid(&id)?, parse_scope(&scope)?)?;
        Ok(())
    })
}

#[tauri::command]
fn scope_overview(
    state: State<'_, AppState>,
    year: i32,
) -> std::result::Result<YearComparisonDto, String> {
    with_db(&state, |db, ledger, _| {
        let current = monthly_scope_series(
            db.conn(),
            ledger.id,
            &format!("{year}-01-01"),
            &format!("{year}-12-31"),
        )?;
        let previous = monthly_scope_series(
            db.conn(),
            ledger.id,
            &format!("{}-01-01", year - 1),
            &format!("{}-12-31", year - 1),
        )?;
        let sum = |points: &[xu_analytics::MonthlyScopePoint], business: bool| -> i64 {
            points
                .iter()
                .map(|point| {
                    if business {
                        point.business_expense_minor
                    } else {
                        point.personal_expense_minor
                    }
                })
                .sum()
        };
        let map = |points: &[xu_analytics::MonthlyScopePoint]| {
            points
                .iter()
                .map(|point| MonthlyScopePointDto {
                    month: point.month.clone(),
                    personal_expense_minor: point.personal_expense_minor,
                    business_expense_minor: point.business_expense_minor,
                    unclassified_expense_minor: point.unclassified_expense_minor,
                    income_minor: point.income_minor,
                })
                .collect::<Vec<_>>()
        };
        let currency = current
            .first()
            .or_else(|| previous.first())
            .map(|_| {
                scope_split(
                    db.conn(),
                    ledger.id,
                    &format!("{year}-01-01"),
                    &format!("{year}-12-31"),
                )
                .map(|split| split.currency)
            })
            .transpose()?
            .unwrap_or_else(|| "VND".to_string());
        Ok(YearComparisonDto {
            year,
            currency,
            current: map(&current),
            previous: map(&previous),
            current_personal_minor: sum(&current, false),
            previous_personal_minor: sum(&previous, false),
            current_business_minor: sum(&current, true),
            previous_business_minor: sum(&previous, true),
        })
    })
}

fn business_report_dto(db: &Db, ledger_id: Uuid, month: Option<&str>) -> Result<BusinessReportDto> {
    let (label, from, to) = month_bounds(month)?;
    let report = business_report(db.conn(), ledger_id, &from, &to)?;
    let with_image = db.receipt_image_transaction_ids(ledger_id)?;
    Ok(BusinessReportDto {
        month: label,
        currency: report.currency,
        from: report.from,
        to: report.to,
        rows: report
            .rows
            .into_iter()
            .map(|row| BusinessRowDto {
                id: row.id.to_string(),
                occurred_date: row.occurred_date,
                note: row.note,
                details: row.details,
                category_name: row.category_name,
                account_name: row.account_name,
                business_party: row.business_party,
                invoice_number: row.invoice_number,
                vat_minor: row.vat_minor,
                vat_base_minor: row.vat_base_minor,
                currency: row.currency,
                amount_minor: row.amount_minor,
                base_amount_minor: row.base_amount_minor,
                fx_rate_num: row.fx_rate_num,
                fx_rate_den: row.fx_rate_den,
                reimbursable: row.reimbursable,
                reported_at: row.reported_at,
                has_receipt_image: with_image.contains(&row.id),
            })
            .collect(),
        row_count: report.row_count,
        total_minor: report.total_minor,
        vat_minor: report.vat_minor,
        reimbursable_minor: report.reimbursable_minor,
        reported_count: report.reported_count,
    })
}

#[tauri::command]
fn business_report_for(
    state: State<'_, AppState>,
    month: Option<String>,
) -> std::result::Result<BusinessReportDto, String> {
    with_db(&state, |db, ledger, _| {
        business_report_dto(db, ledger.id, month.as_deref())
    })
}

#[tauri::command]
fn export_business_report(
    state: State<'_, AppState>,
    month: Option<String>,
    file: String,
    mark_reported: bool,
) -> std::result::Result<BusinessReportDto, String> {
    with_db(&state, |db, ledger, _| {
        let (label, from, to) = month_bounds(month.as_deref())?;
        let report = business_report(db.conn(), ledger.id, &from, &to)?;
        fs::write(Path::new(&file), business_report_csv(&report))
            .with_context(|| format!("không ghi được CSV: {file}"))?;
        if mark_reported {
            db.mark_business_reported(ledger.id, &from, &to)?;
        }
        business_report_dto(db, ledger.id, Some(&label))
    })
}

fn parse_flow_kind(period: &str) -> Result<FlowPeriodKind> {
    match period {
        "week" => Ok(FlowPeriodKind::Week),
        "month" => Ok(FlowPeriodKind::Month),
        other => bail!("kỳ báo cáo không hợp lệ: {other} (chỉ nhận week/month)"),
    }
}

fn latest_saturday(today: time::Date) -> time::Date {
    let monday_index = i64::from(today.weekday().number_days_from_monday());
    let days_since_saturday = (monday_index + 2) % 7;
    today - time::Duration::days(days_since_saturday)
}

fn weekly_reminder_inner(db: &Db, ledger_id: Uuid, today: &str) -> Result<WeeklyReportReminderDto> {
    let today_date = xu_domain::timeutil::parse_date(today)
        .with_context(|| format!("ngày không hợp lệ: {today}"))?;
    let saturday = latest_saturday(today_date);
    let report_date = xu_domain::timeutil::date_to_string(saturday);
    let report = source_flow_report(db.conn(), ledger_id, FlowPeriodKind::Week, &report_date, 0)?;
    let acknowledged = meta_get(db.conn(), WEEKLY_REPORT_ACK_KEY)?.as_deref() == Some(&report.key);
    Ok(WeeklyReportReminderDto {
        week_key: report.key,
        week_label: report.label,
        week_from: report.from,
        week_to: report.to,
        report_date: report_date.clone(),
        today: today.to_string(),
        is_saturday: today == report_date,
        pending: !acknowledged,
        acknowledged,
        currency: report.currency,
        inflow_minor: report.inflow_minor,
        outflow_minor: report.outflow_minor,
        net_minor: report.net_minor,
        transaction_count: report.transaction_count,
    })
}

/// Per-week/month money sources report for the selected anchor date. `period`
/// is `week` or `month`; `history` is how many periods (including the selected
/// one) to include in the history strip.
#[tauri::command]
fn source_flow(
    state: State<'_, AppState>,
    period: String,
    anchor: Option<String>,
    history: Option<u32>,
) -> std::result::Result<xu_analytics::SourceFlowReport, String> {
    let kind = parse_flow_kind(&period).map_err(|error| format!("{error:#}"))?;
    let anchor = anchor.unwrap_or_else(now_local_date_string);
    let history = history.unwrap_or(8).clamp(0, 60);
    with_db(&state, |db, ledger, _| {
        Ok(source_flow_report(
            db.conn(),
            ledger.id,
            kind,
            &anchor,
            history,
        )?)
    })
}

/// The latest weekly report due on Saturday (or the last Saturday if the app
/// opens later), with its acknowledgement state. Used for the in-app reminder
/// banner; nothing is sent anywhere, the state lives in the encrypted DB.
#[tauri::command]
fn weekly_report_reminder(
    state: State<'_, AppState>,
    today: Option<String>,
) -> std::result::Result<WeeklyReportReminderDto, String> {
    let today = today.unwrap_or_else(now_local_date_string);
    with_db(&state, |db, ledger, _| {
        weekly_reminder_inner(db, ledger.id, &today)
    })
}

#[tauri::command]
fn ack_weekly_report(
    state: State<'_, AppState>,
    today: Option<String>,
) -> std::result::Result<WeeklyReportReminderDto, String> {
    let today = today.unwrap_or_else(now_local_date_string);
    with_db(&state, |db, ledger, _| {
        let reminder = weekly_reminder_inner(db, ledger.id, &today)?;
        meta_set(db.conn(), WEEKLY_REPORT_ACK_KEY, &reminder.week_key)?;
        weekly_reminder_inner(db, ledger.id, &today)
    })
}

#[tauri::command]
fn summary(
    state: State<'_, AppState>,
    from: String,
    to: String,
) -> std::result::Result<SummaryDto, String> {
    with_db(&state, |db, ledger, _| {
        let accounts = account_dtos(db, ledger.id)?;
        let totals = net_worth(db.conn(), ledger.id)?
            .into_iter()
            .map(|(currency, balance_minor)| TotalsDto {
                currency,
                balance_minor,
            })
            .collect();
        let flow = cashflow(db.conn(), ledger.id, &from, &to)?;
        let top = top_categories(db.conn(), ledger.id, &from, &to, 5)?
            .into_iter()
            .map(|row| TopCategoryDto {
                name: row.name,
                total_minor: row.total_minor,
                transaction_count: row.transaction_count,
            })
            .collect();
        let split = scope_split(db.conn(), ledger.id, &from, &to)?;
        Ok(SummaryDto {
            accounts,
            totals,
            cashflow: CashflowDto {
                currency: flow.currency,
                income_minor: flow.income_minor,
                expense_minor: flow.expense_minor,
                net_minor: flow.net_minor,
                transaction_count: flow.transaction_count,
            },
            top,
            split: ScopeSplitDto {
                currency: split.currency,
                personal_income_minor: split.personal_income_minor,
                personal_expense_minor: split.personal_expense_minor,
                business_income_minor: split.business_income_minor,
                business_expense_minor: split.business_expense_minor,
                unclassified_expense_minor: split.unclassified_expense_minor,
            },
            pending_count: pending_summary(db.conn(), ledger.id)?,
            from,
            to,
        })
    })
}

#[tauri::command]
fn checkpoints(state: State<'_, AppState>) -> std::result::Result<Vec<CheckpointDriftDto>, String> {
    with_db(&state, |db, ledger, _| {
        Ok(checkpoint_drift(db.conn(), ledger.id)?
            .into_iter()
            .map(|row| CheckpointDriftDto {
                account_id: row.account_id.to_string(),
                name: row.name,
                currency: row.currency,
                as_of: row.as_of,
                checkpoint_minor: row.checkpoint_minor,
                computed_minor: row.computed_minor,
                delta_minor: row.delta_minor,
                pending_rows: row
                    .pending_rows
                    .into_iter()
                    .map(|pending| DriftPendingDto {
                        id: pending.id.to_string(),
                        occurred_date: pending.occurred_date,
                        note: pending.note,
                        amount_minor: pending.amount_minor,
                    })
                    .collect(),
                pending_sum_minor: row.pending_sum_minor,
                gaps: row
                    .gaps
                    .into_iter()
                    .map(|gap| StatementGapDto {
                        from_date: gap.from_date,
                        to_date: gap.to_date,
                        from_balance_minor: gap.from_balance_minor,
                        to_balance_minor: gap.to_balance_minor,
                        missing_minor: gap.missing_minor,
                    })
                    .collect(),
            })
            .collect())
    })
}

#[tauri::command]
fn add_checkpoint(
    state: State<'_, AppState>,
    account_id: String,
    balance: String,
    date: Option<String>,
) -> std::result::Result<(), String> {
    with_db(&state, |db, ledger, _| {
        let account_id = parse_uuid(&account_id)?;
        let account = db
            .get_account(account_id)?
            .ok_or_else(|| anyhow!("không thấy tài khoản {account_id}"))?;
        let currency = Currency::new(&account.currency)?;
        let balance_minor = parse_amount_minor(balance.trim(), &currency)
            .ok_or_else(|| anyhow!("không đọc được số dư: {balance}"))?;
        let as_of = match date
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(raw) => {
                let parsed = parse_date(raw)
                    .map_err(|error| anyhow!("ngày không hợp lệ ({raw}): {error}"))?;
                date_to_string(parsed)
            }
            None => now_local_date_string(),
        };
        db.insert_checkpoint(
            ledger.id,
            NewCheckpoint {
                account_id: account.id,
                as_of,
                balance_minor,
                currency: account.currency.clone(),
                source: "manual".into(),
                import_batch_id: None,
            },
        )?;
        Ok(())
    })
}

#[tauri::command]
fn import_preview(
    state: State<'_, AppState>,
    file: String,
    account_id: String,
    profile_path: String,
) -> std::result::Result<ImportPreviewDto, String> {
    with_db(&state, |db, _, _| {
        let account_id = parse_uuid(&account_id)?;
        let currency = account_currency(db, account_id)?;
        let profile = load_profile(&profile_path)?;
        let read = read_statement_file(Path::new(&file), &profile, &currency, account_id)?;
        Ok(ImportPreviewDto {
            rows: read
                .rows
                .iter()
                .map(|row| PreviewRowDto {
                    line: row.line,
                    occurred_date: row.occurred_date.clone(),
                    amount_minor: row.amount_minor,
                    description: row.description.clone(),
                    fields: row
                        .fields
                        .iter()
                        .map(|(label, value)| DetailField {
                            label: label.clone(),
                            value: value.clone(),
                        })
                        .collect(),
                })
                .collect(),
            errors: read
                .errors
                .iter()
                .map(|error| RowErrorDto {
                    line: error.line,
                    message: error.message.clone(),
                })
                .collect(),
            detected_encoding: read.detected_encoding.to_string(),
        })
    })
}

#[tauri::command]
fn import_statement(
    state: State<'_, AppState>,
    file: String,
    account_id: String,
    profile_path: String,
    confirm: bool,
    categorize: bool,
) -> std::result::Result<ImportReportDto, String> {
    with_db(&state, |db, ledger, _| {
        let account_id = parse_uuid(&account_id)?;
        let currency = account_currency(db, account_id)?;
        let profile = load_profile(&profile_path)?;
        let ingestor = Ingestor::new(db);
        let summary = ingestor.import_statement_file(
            ledger.id,
            account_id,
            Path::new(&file),
            &profile,
            &currency,
            confirm,
        )?;
        if categorize {
            auto_categorize(db, ledger.id)?;
        }
        Ok(ImportReportDto {
            batch_id: summary.batch_id.to_string(),
            inserted: summary.inserted,
            skipped_duplicates: summary.skipped_duplicates,
            failed: summary.failed,
            detected_encoding: summary.detected_encoding,
            row_errors: summary
                .row_errors
                .iter()
                .map(|error| RowErrorDto {
                    line: error.line,
                    message: error.message.clone(),
                })
                .collect(),
        })
    })
}

fn slugify_bank(bank: &str) -> String {
    let mut slug = String::new();
    for ch in bank.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() {
        "statement-profile".to_string()
    } else {
        slug
    }
}

fn save_statement_profile_inner(input: SaveProfileInput) -> Result<String> {
    let clean = |value: Option<String>| {
        value
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let mut profile = StatementProfile {
        bank: input.bank.trim().to_string(),
        delimiter: clean(input.delimiter).map(|v| if v == "\t" { "tab".to_string() } else { v }),
        skip_rows: input.skip_rows,
        amount_convention: input.amount_convention,
        columns: ColumnMap {
            date: input.date.trim().to_string(),
            description: clean(input.description),
            amount: clean(input.amount),
            debit: clean(input.debit),
            credit: clean(input.credit),
            balance: clean(input.balance),
            reference: clean(input.reference),
        },
    };
    // Drop columns that do not belong to the chosen convention, otherwise a
    // leftover value from toggling the form would end up in the TOML.
    match profile.amount_convention {
        AmountConvention::DebitCredit => profile.columns.amount = None,
        AmountConvention::Signed | AmountConvention::AbsoluteDebit => {
            profile.columns.debit = None;
            profile.columns.credit = None;
        }
    }
    let toml = profile.to_toml().map_err(|e| anyhow!("{e}"))?;
    let path = if input.path.trim().is_empty() {
        let dir = dirs::data_dir()
            .ok_or_else(|| anyhow!("không xác định được thư mục dữ liệu"))?
            .join("Flowly")
            .join("statements");
        fs::create_dir_all(&dir)
            .with_context(|| format!("không tạo được thư mục {}", dir.display()))?;
        dir.join(format!("{}.toml", slugify_bank(&profile.bank)))
    } else {
        let mut path = PathBuf::from(input.path.trim());
        if path.extension().is_none() {
            path.set_extension("toml");
        }
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("không tạo được thư mục {}", parent.display()))?;
            }
        }
        path
    };
    fs::write(&path, toml).with_context(|| format!("không ghi được profile {}", path.display()))?;
    Ok(path.display().to_string())
}

#[tauri::command]
fn statement_head(
    file: String,
    max_rows: Option<usize>,
    delimiter: Option<String>,
) -> std::result::Result<StatementHeadDto, String> {
    let bytes = fs::read(Path::new(&file))
        .with_context(|| format!("không đọc được file {file}"))
        .map_err(|e| format!("{e:#}"))?;
    let head = xu_ingest::statement::peek_statement_with_delimiter(
        &bytes,
        max_rows.unwrap_or(12),
        delimiter.as_deref(),
    )
    .map_err(|e| format!("{e:#}"))?;
    Ok(StatementHeadDto {
        format: head.format.to_string(),
        delimiter: head.delimiter.map(str::to_string),
        rows: head.rows,
    })
}

#[tauri::command]
fn save_statement_profile(input: SaveProfileInput) -> std::result::Result<String, String> {
    save_statement_profile_inner(input).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
fn create_backup(
    state: State<'_, AppState>,
    file: String,
    password: String,
) -> std::result::Result<BackupInfoDto, String> {
    with_db(&state, |db, _, _| {
        if password.chars().count() < BACKUP_PASSWORD_MIN {
            bail!("mật khẩu backup phải dài ít nhất {BACKUP_PASSWORD_MIN} ký tự");
        }
        let manifest = xu_backup::create_backup(db, &password, Path::new(&file))?;
        Ok(BackupInfoDto {
            created_at: manifest.created_at,
            transaction_count: manifest.transaction_count,
            pending_count: manifest.pending_count,
            totals_minor: manifest.totals_minor,
        })
    })
}

// ---------------------------------------------------------------------------
// Receipt images (stored compressed, lazy-loaded by the detail view)
// ---------------------------------------------------------------------------

#[tauri::command]
fn save_receipt_image(
    state: State<'_, AppState>,
    transaction_id: String,
    source_path: String,
) -> std::result::Result<ReceiptImageInfoDto, String> {
    let compressed = xu_ocr::receipt_image::compress_receipt_image(Path::new(&source_path))
        .map_err(|error| format!("{error:#}"))?;
    let txn_id = parse_uuid(&transaction_id).map_err(|error| format!("{error:#}"))?;
    with_db(&state, |db, ledger, _| {
        let info = db.create_receipt_image(
            ledger.id,
            txn_id,
            xu_ocr::receipt_image::MIME,
            compressed.width,
            compressed.height,
            &compressed.bytes,
        )?;
        Ok(ReceiptImageInfoDto {
            width: info.width,
            height: info.height,
            byte_size: info.byte_size,
        })
    })
}

#[tauri::command]
fn read_receipt_image(
    state: State<'_, AppState>,
    transaction_id: String,
) -> std::result::Result<Option<String>, String> {
    let txn_id = parse_uuid(&transaction_id).map_err(|error| format!("{error:#}"))?;
    with_db(&state, |db, ledger, _| {
        let Some(image) = db.get_receipt_image(ledger.id, txn_id)? else {
            return Ok(None);
        };
        Ok(Some(format!(
            "data:{};base64,{}",
            image.info.mime,
            base64_encode(&image.data)
        )))
    })
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(b2 & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

// ---------------------------------------------------------------------------
#[tauri::command]
fn read_receipt(path: String) -> std::result::Result<xu_ocr::ReceiptFields, String> {
    xu_ocr::read_receipt(Path::new(&path)).map_err(|error| format!("{error:#}"))
}

#[tauri::command]
fn ocr_status() -> xu_ocr::tesseract::OcrStatus {
    xu_ocr::ocr_status()
}

#[tauri::command]
async fn install_ocr_pack_auto(
    app: tauri::AppHandle,
) -> std::result::Result<xu_ocr::tesseract::OcrStatus, String> {
    use tauri::Emitter;
    match tauri::async_runtime::spawn_blocking(move || {
        xu_ocr::tesseract::auto_install_with(|progress| {
            let _ = app.emit("ocr-install-progress", progress);
        })
        .map_err(|error| format!("{error:#}"))?;
        Ok(xu_ocr::tesseract::status())
    })
    .await
    {
        Ok(result) => result,
        Err(error) => Err(format!("tiến trình cài OCR dừng bất thường: {error}")),
    }
}

#[tauri::command]
fn remove_ocr_pack() -> std::result::Result<xu_ocr::tesseract::OcrStatus, String> {
    xu_ocr::tesseract::remove_pack()
        .map_err(|error| format!("{error:#}"))
        .map(|_| xu_ocr::ocr_status())
}

#[tauri::command]
fn parse_notification(text: String) -> std::result::Result<xu_ingest::ParsedNotification, String> {
    parse_bank_notification(&text).map_err(|error| format!("{error:#}"))
}

#[tauri::command]
fn parse_notifications(text: String) -> Vec<xu_ingest::NotificationBatchItem> {
    xu_ingest::parse_notifications(&text)
}

// Entry point
// ---------------------------------------------------------------------------

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            status,
            list_accounts,
            list_categories,
            add_account,
            add_transaction,
            latest_fx_rate,
            list_transactions,
            list_pending,
            list_unclassified,
            confirm_transactions,
            delete_transaction,
            set_transaction_category,
            set_transaction_scope,
            scope_overview,
            source_flow,
            weekly_report_reminder,
            ack_weekly_report,
            business_report_for,
            export_business_report,
            summary,
            checkpoints,
            add_checkpoint,
            import_preview,
            import_statement,
            statement_head,
            save_statement_profile,
            read_receipt,
            save_receipt_image,
            read_receipt_image,
            ocr_status,
            install_ocr_pack_auto,
            remove_ocr_pack,
            parse_notification,
            parse_notifications,
            create_backup
        ])
        .run(tauri::generate_context!())
        .expect("lỗi khi chạy Xu");
}
