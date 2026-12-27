use rusqlite::{OptionalExtension, Row};
use serde_json::Value;
use time::Duration;
use uuid::Uuid;
use xu_domain::money::Currency;
use xu_domain::timeutil::{format_utc, now_utc, parse_datetime};
use xu_domain::transaction::{
    Channel, ExpenseScope, Source, Status, Transaction, TransactionDetails,
};
use xu_domain::transfer::validate_pair;

use crate::db::Db;
use crate::error::{Result, StorageError};
use crate::repo::to_json;

#[derive(Clone, Debug)]
pub struct NewTransaction {
    pub account_id: Uuid,
    pub amount_minor: i64,
    pub currency: Option<String>,
    /// FX snapshot for non-VND rows: 1 foreign unit = num/den VND.
    pub fx_rate_num: Option<i64>,
    pub fx_rate_den: Option<i64>,
    pub occurred_at: Option<String>,
    pub occurred_date: Option<String>,
    pub category_id: Option<Uuid>,
    pub note: Option<String>,
    pub details: Option<TransactionDetails>,
    pub scope: Option<ExpenseScope>,
    pub business_party: Option<String>,
    pub invoice_number: Option<String>,
    pub vat_minor: Option<i64>,
    pub reimbursable: bool,
    pub status: Status,
    pub source: Source,
    pub channel: Option<Channel>,
    pub external_ref: Option<String>,
    pub balance_after_minor: Option<i64>,
    pub raw_event_id: Option<Uuid>,
    pub import_batch_id: Option<Uuid>,
    pub import_fingerprint: Option<String>,
    pub sources_json: Option<String>,
}

impl NewTransaction {
    pub fn new(account_id: Uuid, amount_minor: i64) -> Self {
        Self {
            account_id,
            amount_minor,
            currency: None,
            fx_rate_num: None,
            fx_rate_den: None,
            occurred_at: None,
            occurred_date: None,
            category_id: None,
            note: None,
            details: None,
            scope: None,
            business_party: None,
            invoice_number: None,
            vat_minor: None,
            reimbursable: false,
            status: Status::Pending,
            source: Source::Manual,
            channel: None,
            external_ref: None,
            balance_after_minor: None,
            raw_event_id: None,
            import_batch_id: None,
            import_fingerprint: None,
            sources_json: None,
        }
    }

    pub fn amount(mut self, amount_minor: i64) -> Self {
        self.amount_minor = amount_minor;
        self
    }

    pub fn currency(mut self, code: impl Into<String>) -> Self {
        self.currency = Some(code.into());
        self
    }

    pub fn fx_rate(mut self, num: i64, den: i64) -> Self {
        self.fx_rate_num = Some(num);
        self.fx_rate_den = Some(den);
        self
    }

    pub fn status(mut self, status: Status) -> Self {
        self.status = status;
        self
    }

    pub fn source(mut self, source: Source) -> Self {
        self.source = source;
        self
    }

    pub fn channel(mut self, channel: Channel) -> Self {
        self.channel = Some(channel);
        self
    }

    pub fn category(mut self, category_id: Uuid) -> Self {
        self.category_id = Some(category_id);
        self
    }

    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// Logs structured details (receipt items, raw notification, statement
    /// row columns) alongside the transaction.
    pub fn details(mut self, details: TransactionDetails) -> Self {
        self.details = Some(details);
        self
    }

    pub fn scope(mut self, scope: ExpenseScope) -> Self {
        self.scope = Some(scope);
        self
    }

    pub fn business_party(mut self, party: impl Into<String>) -> Self {
        self.business_party = Some(party.into());
        self
    }

    pub fn invoice_number(mut self, invoice_number: impl Into<String>) -> Self {
        self.invoice_number = Some(invoice_number.into());
        self
    }

    pub fn vat_minor(mut self, vat_minor: i64) -> Self {
        self.vat_minor = Some(vat_minor);
        self
    }

    pub fn reimbursable(mut self, reimbursable: bool) -> Self {
        self.reimbursable = reimbursable;
        self
    }

    pub fn occurred_at(mut self, occurred_at: impl Into<String>) -> Self {
        self.occurred_at = Some(occurred_at.into());
        self
    }

    pub fn occurred_date(mut self, occurred_date: impl Into<String>) -> Self {
        self.occurred_date = Some(occurred_date.into());
        self
    }

    pub fn external_ref(mut self, external_ref: impl Into<String>) -> Self {
        self.external_ref = Some(external_ref.into());
        self
    }

    pub fn balance_after(mut self, balance_minor: i64) -> Self {
        self.balance_after_minor = Some(balance_minor);
        self
    }

    pub fn raw_event(mut self, raw_event_id: Uuid) -> Self {
        self.raw_event_id = Some(raw_event_id);
        self
    }

    pub fn import_batch(mut self, import_batch_id: Uuid) -> Self {
        self.import_batch_id = Some(import_batch_id);
        self
    }

    pub fn import_fingerprint(mut self, fingerprint: impl Into<String>) -> Self {
        self.import_fingerprint = Some(fingerprint.into());
        self
    }

    pub fn sources_json(mut self, sources_json: impl Into<String>) -> Self {
        self.sources_json = Some(sources_json.into());
        self
    }
}

/// Ordering key for transaction lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TxnSort {
    /// `occurred_at` (most recent first by default).
    #[default]
    Date,
    /// Absolute VND value (`ABS(base_amount_minor)`) so the largest expense or
    /// income comes first when descending.
    Amount,
}

/// Sort direction for transaction lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TxnOrder {
    #[default]
    Desc,
    Asc,
}

#[derive(Clone, Debug, Default)]
pub struct TxnQuery {
    pub status: Option<Status>,
    pub account_id: Option<Uuid>,
    pub category_id: Option<Uuid>,
    pub scope: Option<ExpenseScope>,
    pub from_date: Option<String>,
    pub to_date: Option<String>,
    /// Free-text search over note, business party, invoice number, external
    /// ref, category name and account name (case-insensitive ASCII, substring).
    pub text: Option<String>,
    /// Only rows with no category yet.
    pub uncategorized: bool,
    /// Only rows that have a stored receipt photo.
    pub has_image: bool,
    /// `true` lists rows that were merged into another one (for unmerge);
    /// `false` (default) lists normal rows.
    pub merged: bool,
    /// `true` lists soft-deleted rows that are not merged (the trash view).
    /// Ignored when `merged` is true.
    pub trashed: bool,
    pub sort: TxnSort,
    pub order: TxnOrder,
    pub limit: u32,
    pub offset: u32,
}

/// Two-leg internal transfer request. Amounts keep the sign they have on each
/// account's statement: negative leaves `from_account_id`, positive enters
/// `to_account_id`.
#[derive(Clone, Debug)]
pub struct NewTransfer {
    pub from_account_id: Uuid,
    pub to_account_id: Uuid,
    pub from_amount_minor: i64,
    pub to_amount_minor: i64,
    pub occurred_date: String,
    pub note: Option<String>,
}

/// Full replacement of the user-editable fields of a transaction. Used by the
/// edit form: every field is written, `None` clears it.
#[derive(Clone, Debug)]
pub struct TransactionEdit {
    pub account_id: Uuid,
    pub amount_minor: i64,
    pub currency: Option<String>,
    pub fx_rate_num: Option<i64>,
    pub fx_rate_den: Option<i64>,
    pub occurred_date: String,
    pub category_id: Option<Uuid>,
    pub note: Option<String>,
    pub details: Option<TransactionDetails>,
    pub scope: Option<ExpenseScope>,
    pub business_party: Option<String>,
    pub invoice_number: Option<String>,
    pub vat_minor: Option<i64>,
    pub reimbursable: bool,
}

const TXN_COLS: &str = "id, ledger_id, account_id, amount_minor, currency, scope,
     business_party, invoice_number, vat_minor, reimbursable, reported_at,
     occurred_at,
     occurred_date, category_id, merchant_id, note, details_json, status, source, sources_json, channel,
     external_ref, balance_after_minor, transfer_group_id, suspected_duplicate_of,
     merged_into_id, raw_event_id, import_batch_id, payment_instrument_id, goal_id,
     created_at, updated_at, device_id, deleted_at,
     base_amount_minor, fx_rate_num, fx_rate_den";

fn reduce_rate(num: i64, den: i64) -> (i64, i64) {
    let (mut a, mut b) = (num.abs(), den.abs());
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    let g = a.max(1);
    (num / g, den / g)
}

impl Db {
    /// Latest manual/imported FX rate for 1 `base` = num/den `quote` on or
    /// before `as_of` (inclusive). Used to prefill the Add/Import forms.
    pub fn latest_fx_rate(
        &self,
        base: &str,
        quote: &str,
        as_of: Option<&str>,
    ) -> Result<Option<(i64, i64)>> {
        let base = base.trim().to_ascii_uppercase();
        let quote = quote.trim().to_ascii_uppercase();
        let row = match as_of {
            Some(date) => self
                .conn()
                .query_row(
                    "SELECT rate_num, rate_den FROM fx_rates
                     WHERE base = ?1 AND quote = ?2 AND date <= ?3
                     ORDER BY date DESC, fetched_at DESC LIMIT 1",
                    rusqlite::params![base, quote, date],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
                )
                .optional()?,
            None => self
                .conn()
                .query_row(
                    "SELECT rate_num, rate_den FROM fx_rates
                     WHERE base = ?1 AND quote = ?2
                     ORDER BY date DESC, fetched_at DESC LIMIT 1",
                    rusqlite::params![base, quote],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
                )
                .optional()?,
        };
        Ok(row)
    }

    pub fn create_transaction(&self, ledger_id: Uuid, new: NewTransaction) -> Result<Transaction> {
        let account = self
            .get_account(new.account_id)?
            .ok_or_else(|| StorageError::NotFound(format!("account {}", new.account_id)))?;
        if account.ledger_id != ledger_id {
            return Err(StorageError::Other(
                "account does not belong to this ledger".into(),
            ));
        }
        let currency = Currency::new(new.currency.as_deref().unwrap_or(&account.currency))?;
        // A VND account may receive foreign-original card/invoice charges
        // (converted to VND via `base_amount_minor`). Other accounts keep
        // their own currency so balances never add different units.
        if currency.code() != account.currency && account.currency != Currency::VND {
            return Err(StorageError::Other(format!(
                "tài khoản {} dùng {}, không nhận giao dịch {}",
                account.name,
                account.currency,
                currency.code()
            )));
        }
        let (base_amount_minor, fx_rate_num, fx_rate_den) = if currency.code() == Currency::VND {
            (new.amount_minor, None, None)
        } else {
            let (num, den) = match (new.fx_rate_num, new.fx_rate_den) {
                (Some(num), Some(den)) if num > 0 && den > 0 => reduce_rate(num, den),
                _ => {
                    return Err(StorageError::Other(format!(
                        "giao dịch {} cần tỷ giá VND (1 {} = ? VND)",
                        currency.code(),
                        currency.code()
                    )));
                }
            };
            let base = xu_domain::money::convert_to_vnd(new.amount_minor, &currency, num, den)?;
            (base, Some(num), Some(den))
        };
        if let Some(vat) = new.vat_minor {
            if vat < 0 || vat > new.amount_minor.abs() {
                return Err(StorageError::Other(
                    "VAT must be between 0 and the absolute transaction amount".into(),
                ));
            }
        }

        let occurred_at = match new.occurred_at {
            Some(value) => xu_domain::timeutil::format_utc(parse_datetime(&value)?),
            None => now_utc(),
        };
        let occurred_date = new
            .occurred_date
            .unwrap_or_else(|| occurred_at[..10].to_string());
        xu_domain::timeutil::parse_date(&occurred_date)?;

        let sources_json = new.sources_json.unwrap_or_else(|| {
            let entry = serde_json::json!({
                "source": new.source.as_str(),
                "external_ref": new.external_ref,
            });
            serde_json::json!([entry]).to_string()
        });

        let hlc = self.next_hlc()?;
        let details_json = match new.details.as_ref().filter(|details| !details.is_empty()) {
            Some(details) => Some(
                serde_json::to_string(details)
                    .map_err(|error| StorageError::Other(format!("details JSON: {error}")))?,
            ),
            None => None,
        };
        let txn = Transaction {
            id: Uuid::now_v7(),
            ledger_id,
            account_id: new.account_id,
            amount_minor: new.amount_minor,
            currency: currency.code().to_string(),
            base_amount_minor,
            fx_rate_num,
            fx_rate_den,
            scope: new.scope,
            business_party: new.business_party,
            invoice_number: new.invoice_number,
            vat_minor: new.vat_minor,
            reimbursable: new.reimbursable,
            reported_at: None,
            occurred_at,
            occurred_date,
            category_id: new.category_id,
            merchant_id: None,
            note: new.note,
            details_json,
            status: new.status,
            source: new.source,
            sources_json,
            channel: new.channel,
            external_ref: new.external_ref,
            balance_after_minor: new.balance_after_minor,
            transfer_group_id: None,
            suspected_duplicate_of: None,
            merged_into_id: None,
            raw_event_id: new.raw_event_id,
            import_batch_id: new.import_batch_id,
            payment_instrument_id: None,
            goal_id: None,
            created_at: now_utc(),
            updated_at: hlc.to_string(),
            device_id: self.device_id().to_string(),
            deleted_at: None,
        };

        let tx = self.conn().unchecked_transaction()?;
        let insert = tx.execute(
            "INSERT INTO transactions
               (id, ledger_id, account_id, amount_minor, currency, scope, business_party,
                invoice_number, vat_minor, reimbursable, reported_at, occurred_at,
                occurred_date,
                category_id, merchant_id, note, details_json, status, source, sources_json, channel,
                external_ref, balance_after_minor, transfer_group_id, suspected_duplicate_of,
                merged_into_id, raw_event_id, import_batch_id, import_fingerprint,
                payment_instrument_id, goal_id, created_at, updated_at, device_id, deleted_at,
                base_amount_minor, fx_rate_num, fx_rate_den)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                     ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27,
                     ?28, ?29, ?30, ?31, ?32, ?33, ?34, ?35, ?36, ?37, ?38)",
            rusqlite::params![
                txn.id.to_string(),
                txn.ledger_id.to_string(),
                txn.account_id.to_string(),
                txn.amount_minor,
                txn.currency,
                txn.scope.map(|s| s.as_str()),
                txn.business_party,
                txn.invoice_number,
                txn.vat_minor,
                i64::from(txn.reimbursable),
                txn.reported_at,
                txn.occurred_at,
                txn.occurred_date,
                txn.category_id.map(|v| v.to_string()),
                txn.merchant_id.map(|v| v.to_string()),
                txn.note,
                txn.details_json,
                txn.status.as_str(),
                txn.source.as_str(),
                txn.sources_json,
                txn.channel.map(|c| c.as_str()),
                txn.external_ref,
                txn.balance_after_minor,
                txn.transfer_group_id.map(|v| v.to_string()),
                txn.suspected_duplicate_of.map(|v| v.to_string()),
                txn.merged_into_id.map(|v| v.to_string()),
                txn.raw_event_id.map(|v| v.to_string()),
                txn.import_batch_id.map(|v| v.to_string()),
                new.import_fingerprint,
                txn.payment_instrument_id.map(|v| v.to_string()),
                txn.goal_id.map(|v| v.to_string()),
                txn.created_at,
                txn.updated_at,
                txn.device_id,
                txn.deleted_at,
                txn.base_amount_minor,
                txn.fx_rate_num,
                txn.fx_rate_den,
            ],
        );
        if let Err(err) = insert {
            return Err(map_insert_error(err));
        }
        if let (Some(num), Some(den)) = (txn.fx_rate_num, txn.fx_rate_den) {
            // Remember the manual rate per day so the next form can prefill it.
            tx.execute(
                "INSERT INTO fx_rates
                   (date, base, quote, rate_num, rate_den, source, fetched_at)
                 VALUES (?1, ?2, 'VND', ?3, ?4, 'manual', ?5)
                 ON CONFLICT(date, base, quote, source) DO UPDATE SET
                   rate_num = excluded.rate_num,
                   rate_den = excluded.rate_den,
                   fetched_at = excluded.fetched_at",
                rusqlite::params![txn.occurred_date, txn.currency, num, den, txn.created_at],
            )?;
        }
        self.append_op(
            &tx,
            ledger_id,
            &hlc,
            "transaction",
            txn.id,
            "create",
            &to_json(&txn)?,
        )?;
        tx.commit()?;
        Ok(txn)
    }

    /// Replace every user-editable field of a non-transfer, non-merged
    /// transaction, recalculating the VND base amount and FX snapshot.
    pub fn update_transaction(&self, id: Uuid, edit: TransactionEdit) -> Result<Transaction> {
        let txn = self
            .get_transaction(id)?
            .ok_or_else(|| StorageError::NotFound(format!("transaction {id}")))?;
        if txn.deleted_at.is_some() || txn.merged_into_id.is_some() {
            return Err(StorageError::Other(
                "không sửa được giao dịch đã xoá hoặc đã gộp".into(),
            ));
        }
        if txn.transfer_group_id.is_some() {
            return Err(StorageError::Other(
                "giao dịch chuyển khoản nội bộ: hủy liên kết chuyển khoản trước khi sửa".into(),
            ));
        }
        let account = self
            .get_account(edit.account_id)?
            .ok_or_else(|| StorageError::NotFound(format!("account {}", edit.account_id)))?;
        if account.ledger_id != txn.ledger_id {
            return Err(StorageError::Other(
                "account does not belong to this ledger".into(),
            ));
        }
        if account.is_archived && account.id != txn.account_id {
            return Err(StorageError::Other(format!(
                "tài khoản {} đã lưu trữ",
                account.name
            )));
        }
        let currency = Currency::new(
            edit.currency
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or(&account.currency),
        )?;
        if currency.code() != account.currency && account.currency != Currency::VND {
            return Err(StorageError::Other(format!(
                "tài khoản {} dùng {}, không nhận giao dịch {}",
                account.name,
                account.currency,
                currency.code()
            )));
        }
        if edit.amount_minor == 0 {
            return Err(StorageError::Other("số tiền phải khác 0".into()));
        }
        let (base_amount_minor, fx_rate_num, fx_rate_den) = if currency.code() == Currency::VND {
            (edit.amount_minor, None, None)
        } else {
            let (num, den) = match (edit.fx_rate_num, edit.fx_rate_den) {
                (Some(num), Some(den)) if num > 0 && den > 0 => reduce_rate(num, den),
                _ => {
                    return Err(StorageError::Other(format!(
                        "giao dịch {} cần tỷ giá VND (1 {} = ? VND)",
                        currency.code(),
                        currency.code()
                    )));
                }
            };
            let base = xu_domain::money::convert_to_vnd(edit.amount_minor, &currency, num, den)?;
            (base, Some(num), Some(den))
        };
        if let Some(vat) = edit.vat_minor {
            if vat < 0 || vat > edit.amount_minor.abs() {
                return Err(StorageError::Other(
                    "VAT must be between 0 and the absolute transaction amount".into(),
                ));
            }
        }
        let occurred_date = edit.occurred_date.trim().to_string();
        xu_domain::timeutil::parse_date(&occurred_date)?;
        let time_suffix = txn
            .occurred_at
            .get(10..)
            .filter(|suffix| suffix.starts_with('T'))
            .unwrap_or("T00:00:00.000000Z");
        let occurred_at = format!("{occurred_date}{time_suffix}");
        if let Some(category_id) = edit.category_id {
            let exists: bool = self.conn().query_row(
                "SELECT EXISTS(SELECT 1 FROM categories
                               WHERE id = ?1 AND ledger_id = ?2 AND deleted_at IS NULL)",
                rusqlite::params![category_id.to_string(), txn.ledger_id.to_string()],
                |row| row.get(0),
            )?;
            if !exists {
                return Err(StorageError::Other(
                    "danh mục không thuộc sổ này hoặc đã xoá".into(),
                ));
            }
        }
        let details_json = match edit.details.as_ref().filter(|details| !details.is_empty()) {
            Some(details) => Some(
                serde_json::to_string(details)
                    .map_err(|error| StorageError::Other(format!("details JSON: {error}")))?,
            ),
            None => None,
        };
        let hlc = self.next_hlc()?;
        let updated = Transaction {
            id: txn.id,
            ledger_id: txn.ledger_id,
            account_id: edit.account_id,
            amount_minor: edit.amount_minor,
            currency: currency.code().to_string(),
            base_amount_minor,
            fx_rate_num,
            fx_rate_den,
            scope: edit.scope,
            business_party: edit.business_party,
            invoice_number: edit.invoice_number,
            vat_minor: edit.vat_minor,
            reimbursable: edit.reimbursable,
            reported_at: txn.reported_at,
            occurred_at,
            occurred_date,
            category_id: edit.category_id,
            merchant_id: txn.merchant_id,
            note: edit.note,
            details_json,
            status: txn.status,
            source: txn.source,
            sources_json: txn.sources_json,
            channel: txn.channel,
            external_ref: txn.external_ref,
            balance_after_minor: txn.balance_after_minor,
            transfer_group_id: None,
            suspected_duplicate_of: txn.suspected_duplicate_of,
            merged_into_id: None,
            raw_event_id: txn.raw_event_id,
            import_batch_id: txn.import_batch_id,
            payment_instrument_id: txn.payment_instrument_id,
            goal_id: txn.goal_id,
            created_at: txn.created_at,
            updated_at: hlc.to_string(),
            device_id: self.device_id().to_string(),
            deleted_at: None,
        };
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE transactions
             SET account_id = ?1, amount_minor = ?2, currency = ?3, base_amount_minor = ?4,
                 fx_rate_num = ?5, fx_rate_den = ?6, scope = ?7, business_party = ?8,
                 invoice_number = ?9, vat_minor = ?10, reimbursable = ?11,
                 occurred_at = ?12, occurred_date = ?13, category_id = ?14, note = ?15,
                 details_json = ?16, updated_at = ?17, device_id = ?18
             WHERE id = ?19",
            rusqlite::params![
                updated.account_id.to_string(),
                updated.amount_minor,
                updated.currency,
                updated.base_amount_minor,
                updated.fx_rate_num,
                updated.fx_rate_den,
                updated.scope.map(|s| s.as_str()),
                updated.business_party,
                updated.invoice_number,
                updated.vat_minor,
                i64::from(updated.reimbursable),
                updated.occurred_at,
                updated.occurred_date,
                updated.category_id.map(|v| v.to_string()),
                updated.note,
                updated.details_json,
                hlc.to_string(),
                self.device_id(),
                id.to_string(),
            ],
        )?;
        if let (Some(num), Some(den)) = (updated.fx_rate_num, updated.fx_rate_den) {
            tx.execute(
                "INSERT INTO fx_rates
                   (date, base, quote, rate_num, rate_den, source, fetched_at)
                 VALUES (?1, ?2, 'VND', ?3, ?4, 'manual', ?5)
                 ON CONFLICT(date, base, quote, source) DO UPDATE SET
                   rate_num = excluded.rate_num,
                   rate_den = excluded.rate_den,
                   fetched_at = excluded.fetched_at",
                rusqlite::params![
                    updated.occurred_date,
                    updated.currency,
                    num,
                    den,
                    updated.created_at
                ],
            )?;
        }
        self.append_op(
            &tx,
            updated.ledger_id,
            &hlc,
            "transaction",
            updated.id,
            "patch",
            &to_json(&updated)?,
        )?;
        tx.commit()?;
        Ok(updated)
    }

    /// Break the link between both legs of an internal transfer so each leg can
    /// be edited/deleted or re-linked. Keeps the `transfer_groups` row as
    /// `broken` history and logs `transfer_unlink` for both legs.
    pub fn unlink_transfer(&self, transaction_id: Uuid) -> Result<usize> {
        let txn = self
            .get_transaction(transaction_id)?
            .ok_or_else(|| StorageError::NotFound(format!("transaction {transaction_id}")))?;
        let Some(group_id) = txn.transfer_group_id else {
            return Err(StorageError::Other(
                "giao dịch không thuộc chuyển khoản nội bộ".into(),
            ));
        };
        let ids: Vec<Uuid> = {
            let mut stmt = self.conn().prepare(
                "SELECT id FROM transactions
                 WHERE transfer_group_id = ?1 AND deleted_at IS NULL",
            )?;
            let rows = stmt.query_map([group_id.to_string()], |row| {
                crate::repo::get_uuid(row, "id")
            })?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE transactions SET transfer_group_id = NULL, updated_at = ?1, device_id = ?2
             WHERE transfer_group_id = ?3",
            rusqlite::params![hlc.to_string(), self.device_id(), group_id.to_string()],
        )?;
        tx.execute(
            "UPDATE transfer_groups
             SET status = 'broken', deleted_at = ?1, updated_at = ?1, device_id = ?2
             WHERE id = ?3",
            rusqlite::params![hlc.to_string(), self.device_id(), group_id.to_string()],
        )?;
        for id in &ids {
            self.append_op(
                &tx,
                txn.ledger_id,
                &hlc,
                "transaction",
                *id,
                "transfer_unlink",
                &serde_json::json!({ "group_id": group_id }),
            )?;
        }
        tx.commit()?;
        Ok(ids.len())
    }

    pub fn get_transaction(&self, id: Uuid) -> Result<Option<Transaction>> {
        let sql = format!("SELECT {TXN_COLS} FROM transactions WHERE id = ?1");
        Ok(self
            .conn()
            .query_row(&sql, [id.to_string()], map_transaction)
            .optional()?)
    }

    pub fn query_transactions(
        &self,
        ledger_id: Uuid,
        query: &TxnQuery,
    ) -> Result<Vec<Transaction>> {
        let sql = format!(
            "SELECT {TXN_COLS} FROM transactions t
             WHERE {}
             ORDER BY {}
             LIMIT ?12 OFFSET ?13",
            txn_filter_sql(),
            txn_order_sql(query.sort, query.order)
        );
        let limit = if query.limit == 0 { 50 } else { query.limit } as i64;
        let offset = i64::from(query.offset);
        let mut values = txn_filter_params(ledger_id, query);
        values.push(rusqlite::types::Value::Integer(limit));
        values.push(rusqlite::types::Value::Integer(offset));
        let mut stmt = self.conn().prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(values), map_transaction)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    /// Total number of rows matching the same filters as `query_transactions`
    /// (ignores `limit`/`offset`), for pagination.
    pub fn count_transactions(&self, ledger_id: Uuid, query: &TxnQuery) -> Result<i64> {
        let sql = format!(
            "SELECT count(*) FROM transactions t WHERE {}",
            txn_filter_sql()
        );
        let values = txn_filter_params(ledger_id, query);
        // The filter SQL only references ?1..?11; bind the first 11 values.
        let mut stmt = self.conn().prepare(&sql)?;
        let total = stmt.query_row(
            rusqlite::params_from_iter(values.into_iter().take(11)),
            |row| row.get(0),
        )?;
        Ok(total)
    }

    pub fn list_pending(&self, ledger_id: Uuid, limit: u32) -> Result<Vec<Transaction>> {
        self.query_transactions(
            ledger_id,
            &TxnQuery {
                status: Some(Status::Pending),
                limit,
                ..Default::default()
            },
        )
    }

    /// Confirmed expenses still missing a personal/business scope (the
    /// analytics "Chưa phân loại" bucket) or a category. They already affect
    /// balances/reports, so they must stay reachable for classification after
    /// approval. Scope-less rows sort first because they drive the report
    /// total.
    pub fn list_confirmed_unclassified(
        &self,
        ledger_id: Uuid,
        limit: u32,
    ) -> Result<Vec<Transaction>> {
        let sql = format!(
            "SELECT {TXN_COLS} FROM transactions
             WHERE ledger_id = ?1
               AND status = 'confirmed'
               AND deleted_at IS NULL
               AND merged_into_id IS NULL
               AND transfer_group_id IS NULL
               AND base_amount_minor < 0
               AND (scope IS NULL OR category_id IS NULL)
             ORDER BY (scope IS NULL) DESC, occurred_at DESC, id DESC
             LIMIT ?2"
        );
        let limit = if limit == 0 { 500 } else { limit } as i64;
        let mut stmt = self.conn().prepare(&sql)?;
        let rows = stmt.query_map(
            rusqlite::params![ledger_id.to_string(), limit],
            map_transaction,
        )?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn pending_count(&self, ledger_id: Uuid) -> Result<i64> {
        Ok(self.conn().query_row(
            "SELECT count(*) FROM transactions
             WHERE ledger_id = ?1 AND status = 'pending' AND deleted_at IS NULL
               AND merged_into_id IS NULL",
            [ledger_id.to_string()],
            |row| row.get(0),
        )?)
    }

    pub fn confirm_transactions(&self, ids: &[Uuid]) -> Result<usize> {
        let mut confirmed = 0;
        for id in ids {
            let Some(txn) = self.get_transaction(*id)? else {
                continue;
            };
            if txn.status == Status::Confirmed || txn.deleted_at.is_some() {
                continue;
            }
            let hlc = self.next_hlc()?;
            let tx = self.conn().unchecked_transaction()?;
            let changed = tx.execute(
                "UPDATE transactions
                 SET status = 'confirmed', updated_at = ?1, device_id = ?2
                 WHERE id = ?3 AND status = 'pending' AND deleted_at IS NULL",
                rusqlite::params![hlc.to_string(), self.device_id(), id.to_string()],
            )?;
            if changed > 0 {
                self.append_op(
                    &tx,
                    txn.ledger_id,
                    &hlc,
                    "transaction",
                    *id,
                    "patch",
                    &serde_json::json!({ "status": "confirmed" }),
                )?;
                confirmed += 1;
            }
            tx.commit()?;
        }
        Ok(confirmed)
    }

    pub fn soft_delete_transaction(&self, id: Uuid) -> Result<()> {
        let txn = self
            .get_transaction(id)?
            .ok_or_else(|| StorageError::NotFound(format!("transaction {id}")))?;
        if txn.deleted_at.is_some() {
            return Ok(());
        }
        if txn.transfer_group_id.is_some() {
            return Err(StorageError::Other(
                "cannot delete one leg of a transfer; unlink the transfer first".into(),
            ));
        }
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE transactions SET deleted_at = ?1, updated_at = ?1, device_id = ?2
             WHERE id = ?3",
            rusqlite::params![hlc.to_string(), self.device_id(), id.to_string()],
        )?;
        self.append_op(
            &tx,
            txn.ledger_id,
            &hlc,
            "transaction",
            id,
            "delete",
            &serde_json::json!({}),
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Restore a soft-deleted transaction from the trash. Idempotent on live
    /// rows; merged rows must be restored with `unmerge_transaction` instead.
    pub fn restore_transaction(&self, id: Uuid) -> Result<()> {
        let txn = self
            .get_transaction(id)?
            .ok_or_else(|| StorageError::NotFound(format!("transaction {id}")))?;
        if txn.merged_into_id.is_some() {
            return Err(StorageError::Other(
                "giao dịch đã gộp — dùng hoàn tác gộp để khôi phục".into(),
            ));
        }
        if txn.deleted_at.is_none() {
            return Ok(());
        }
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE transactions SET deleted_at = NULL, updated_at = ?1, device_id = ?2
             WHERE id = ?3 AND merged_into_id IS NULL",
            rusqlite::params![hlc.to_string(), self.device_id(), id.to_string()],
        )?;
        self.append_op(
            &tx,
            txn.ledger_id,
            &hlc,
            "transaction",
            id,
            "restore",
            &serde_json::json!({}),
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Merge `merged` into `survivor`: deterministic, keeps both raw events so
    /// `unmerge` can restore the lost record (plan-v3 §3.5).
    pub fn merge_transactions(&self, survivor_id: Uuid, merged_id: Uuid) -> Result<()> {
        if survivor_id == merged_id {
            return Err(StorageError::Other(
                "cannot merge a transaction into itself".into(),
            ));
        }
        let survivor = self
            .get_transaction(survivor_id)?
            .ok_or_else(|| StorageError::NotFound(format!("transaction {survivor_id}")))?;
        let merged = self
            .get_transaction(merged_id)?
            .ok_or_else(|| StorageError::NotFound(format!("transaction {merged_id}")))?;
        if merged.deleted_at.is_some() {
            return Ok(());
        }
        if survivor.transfer_group_id.is_some() || merged.transfer_group_id.is_some() {
            return Err(StorageError::Other(
                "merge of transfer legs must be handled by transfer rules".into(),
            ));
        }

        let sources = union_sources(&survivor.sources_json, &merged.sources_json);
        let details = merge_details(
            survivor.details_json.as_deref(),
            merged.details_json.as_deref(),
        );
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE transactions
             SET sources_json = ?1, details_json = ?2, updated_at = ?3, device_id = ?4
             WHERE id = ?5",
            rusqlite::params![
                sources.to_string(),
                details,
                hlc.to_string(),
                self.device_id(),
                survivor_id.to_string()
            ],
        )?;
        tx.execute(
            "UPDATE transactions
             SET merged_into_id = ?1, deleted_at = ?2, updated_at = ?2, device_id = ?3,
                 sources_json = ?4
             WHERE id = ?5",
            rusqlite::params![
                survivor_id.to_string(),
                hlc.to_string(),
                self.device_id(),
                sources.to_string(),
                merged_id.to_string()
            ],
        )?;
        self.append_op(
            &tx,
            survivor.ledger_id,
            &hlc,
            "transaction",
            survivor_id,
            "merge",
            &serde_json::json!({
                "survivor_id": survivor_id,
                "merged_id": merged_id,
                "sources": sources,
            }),
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn unmerge_transaction(&self, merged_id: Uuid) -> Result<()> {
        let merged = self
            .get_transaction(merged_id)?
            .ok_or_else(|| StorageError::NotFound(format!("transaction {merged_id}")))?;
        if merged.merged_into_id.is_none() {
            return Err(StorageError::Other("transaction is not merged".into()));
        }
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE transactions
             SET merged_into_id = NULL, deleted_at = NULL, updated_at = ?1, device_id = ?2
             WHERE id = ?3",
            rusqlite::params![hlc.to_string(), self.device_id(), merged_id.to_string()],
        )?;
        self.append_op(
            &tx,
            merged.ledger_id,
            &hlc,
            "transaction",
            merged_id,
            "unmerge",
            &serde_json::json!({
                "survivor_id": merged.merged_into_id,
                "merged_id": merged_id,
            }),
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Link two confirmed/pending legs as an internal transfer.
    pub fn link_transfer(&self, from_id: Uuid, to_id: Uuid, confirmed: bool) -> Result<Uuid> {
        let from = self
            .get_transaction(from_id)?
            .ok_or_else(|| StorageError::NotFound(format!("transaction {from_id}")))?;
        let to = self
            .get_transaction(to_id)?
            .ok_or_else(|| StorageError::NotFound(format!("transaction {to_id}")))?;
        if from.account_id == to.account_id {
            return Err(StorageError::Other(
                "transfer legs must be on different accounts".into(),
            ));
        }
        if from.transfer_group_id.is_some() || to.transfer_group_id.is_some() {
            return Err(StorageError::Other(
                "transaction already in a transfer".into(),
            ));
        }
        let from_ccy = Currency::new(&from.currency)?;
        let to_ccy = Currency::new(&to.currency)?;
        let rate = validate_pair(from.amount_minor, &from_ccy, to.amount_minor, &to_ccy)?;

        let group_id = Uuid::now_v7();
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "INSERT INTO transfer_groups
               (id, ledger_id, from_transaction_id, to_transaction_id, rate_num, rate_den,
                status, created_at, updated_at, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9)",
            rusqlite::params![
                group_id.to_string(),
                from.ledger_id.to_string(),
                from_id.to_string(),
                to_id.to_string(),
                rate.map(|r| r.num),
                rate.map(|r| r.den),
                if confirmed { "confirmed" } else { "proposed" },
                hlc.to_string(),
                self.device_id(),
            ],
        )?;
        tx.execute(
            "UPDATE transactions SET transfer_group_id = ?1, updated_at = ?2, device_id = ?3
             WHERE id IN (?4, ?5)",
            rusqlite::params![
                group_id.to_string(),
                hlc.to_string(),
                self.device_id(),
                from_id.to_string(),
                to_id.to_string()
            ],
        )?;
        let payload = serde_json::json!({
            "group_id": group_id,
            "from_id": from_id,
            "to_id": to_id,
            "rate": rate.map(|r| serde_json::json!({ "num": r.num, "den": r.den })),
        });
        for id in [from_id, to_id] {
            self.append_op(
                &tx,
                from.ledger_id,
                &hlc,
                "transaction",
                id,
                "transfer_link",
                &payload,
            )?;
        }
        tx.commit()?;
        Ok(group_id)
    }

    /// Create both legs of an internal transfer (confirmed) on two different
    /// accounts and link them in one `transfer_groups` row. Same-currency legs
    /// must be equal and opposite; cross-currency legs keep both real amounts
    /// and derive the rate. If linking fails both freshly inserted legs are
    /// soft-deleted so no unlinked half-transfer is left behind.
    pub fn create_transfer(
        &self,
        ledger_id: Uuid,
        new: NewTransfer,
    ) -> Result<(Transaction, Transaction, Uuid)> {
        let from_account = self
            .get_account(new.from_account_id)?
            .filter(|account| account.ledger_id == ledger_id && account.deleted_at.is_none())
            .ok_or_else(|| StorageError::Other("tài khoản nguồn không tồn tại".into()))?;
        let to_account = self
            .get_account(new.to_account_id)?
            .filter(|account| account.ledger_id == ledger_id && account.deleted_at.is_none())
            .ok_or_else(|| StorageError::Other("tài khoản đích không tồn tại".into()))?;
        if from_account.is_archived || to_account.is_archived {
            return Err(StorageError::Other(
                "không chuyển khoản trên tài khoản đã lưu trữ".into(),
            ));
        }
        if from_account.id == to_account.id {
            return Err(StorageError::Other(
                "tài khoản nguồn và đích phải khác nhau".into(),
            ));
        }
        if new.from_amount_minor >= 0 {
            return Err(StorageError::Other(
                "số tiền đi phải là số âm (tiền rời tài khoản nguồn)".into(),
            ));
        }
        if new.to_amount_minor <= 0 {
            return Err(StorageError::Other(
                "số tiền đến phải là số dương (tiền vào tài khoản đích)".into(),
            ));
        }
        let from_ccy = Currency::new(&from_account.currency)?;
        let to_ccy = Currency::new(&to_account.currency)?;
        validate_pair(
            new.from_amount_minor,
            &from_ccy,
            new.to_amount_minor,
            &to_ccy,
        )?;
        // Foreign-currency legs store a VND snapshot (`base_amount_minor`).
        // One leg in VND gives that snapshot for both legs; two different
        // foreign accounts would need external VND rates, so keep that out.
        let fx_for = |currency: &Currency,
                      amount_minor: i64,
                      vnd_value: i64|
         -> Result<Option<(i64, i64)>> {
            if currency.code() == Currency::VND {
                return Ok(None);
            }
            let unit = 10_i128.pow(currency.minor_unit());
            let mut num = i128::from(vnd_value) * unit;
            let mut den = i128::from(amount_minor.abs());
            if num <= 0 || den <= 0 {
                return Err(StorageError::Other(
                    "số tiền chuyển khoản không hợp lệ".into(),
                ));
            }
            let (mut a, mut b) = (num, den);
            while b != 0 {
                let rem = a % b;
                a = b;
                b = rem;
            }
            num /= a;
            den /= a;
            let num = i64::try_from(num)
                .map_err(|_| StorageError::Other("tỷ giá chuyển khoản vượt giới hạn".into()))?;
            let den = i64::try_from(den)
                .map_err(|_| StorageError::Other("tỷ giá chuyển khoản vượt giới hạn".into()))?;
            Ok(Some((num, den)))
        };
        if from_ccy.code() != Currency::VND && to_ccy.code() != Currency::VND {
            return Err(StorageError::Other(
                "chuyển khoản ngoại tệ sang ngoại tệ khác chưa hỗ trợ; cần một tài khoản VND"
                    .into(),
            ));
        }
        let from_fx = if from_ccy.code() == Currency::VND {
            None
        } else {
            fx_for(&from_ccy, new.from_amount_minor, new.to_amount_minor)?
        };
        let to_fx = if to_ccy.code() == Currency::VND {
            None
        } else {
            fx_for(&to_ccy, new.to_amount_minor, new.from_amount_minor.abs())?
        };
        let occurred_date = xu_domain::timeutil::date_to_string(xu_domain::timeutil::parse_date(
            &new.occurred_date,
        )?);
        let occurred_at = format!("{occurred_date}T00:00:00.000000Z");
        let note_base = new
            .note
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());

        let suffix = |base: String| -> String {
            match note_base {
                Some(note) => format!("{base} — {note}"),
                None => base,
            }
        };
        let mut from_new = NewTransaction::new(from_account.id, new.from_amount_minor)
            .currency(from_account.currency.clone())
            .status(Status::Confirmed)
            .source(Source::Manual)
            .occurred_date(occurred_date.clone())
            .occurred_at(occurred_at.clone())
            .note(suffix(format!("Chuyển khoản nội bộ → {}", to_account.name)));
        if let Some((num, den)) = from_fx {
            from_new = from_new.fx_rate(num, den);
        }
        let from_leg = self.create_transaction(ledger_id, from_new);
        let from_leg = match from_leg {
            Ok(txn) => txn,
            Err(error) => return Err(error),
        };
        let mut to_new = NewTransaction::new(to_account.id, new.to_amount_minor)
            .currency(to_account.currency.clone())
            .status(Status::Confirmed)
            .source(Source::Manual)
            .occurred_date(occurred_date.clone())
            .occurred_at(occurred_at.clone())
            .note(suffix(format!(
                "Chuyển khoản nội bộ ← {}",
                from_account.name
            )));
        if let Some((num, den)) = to_fx {
            to_new = to_new.fx_rate(num, den);
        }
        let to_leg = self.create_transaction(ledger_id, to_new);
        let to_leg = match to_leg {
            Ok(txn) => txn,
            Err(error) => {
                let _ = self.soft_delete_transaction(from_leg.id);
                return Err(error);
            }
        };
        match self.link_transfer(from_leg.id, to_leg.id, true) {
            Ok(group_id) => {
                let from = self.get_transaction(from_leg.id)?.ok_or_else(|| {
                    StorageError::NotFound(format!("transaction {}", from_leg.id))
                })?;
                let to = self
                    .get_transaction(to_leg.id)?
                    .ok_or_else(|| StorageError::NotFound(format!("transaction {}", to_leg.id)))?;
                Ok((from, to, group_id))
            }
            Err(error) => {
                let _ = self.soft_delete_transaction(to_leg.id);
                let _ = self.soft_delete_transaction(from_leg.id);
                Err(error)
            }
        }
    }

    /// Non-deleted, non-merged candidates on the same account around a timestamp
    /// (used by the cross-source dedup rules).
    pub fn find_duplicate_candidates(
        &self,
        account_id: Uuid,
        amount_minor: i64,
        occurred_at: &str,
        window_secs: i64,
    ) -> Result<Vec<Transaction>> {
        let anchor = parse_datetime(occurred_at)?;
        let from = format_utc(anchor - Duration::seconds(window_secs));
        let to = format_utc(anchor + Duration::seconds(window_secs));
        let sql = format!(
            "SELECT {TXN_COLS} FROM transactions
             WHERE account_id = ?1 AND amount_minor = ?2
               AND deleted_at IS NULL AND merged_into_id IS NULL
               AND occurred_at BETWEEN ?3 AND ?4
             ORDER BY occurred_at, id"
        );
        let mut stmt = self.conn().prepare(&sql)?;
        let rows = stmt.query_map(
            rusqlite::params![account_id.to_string(), amount_minor, from, to],
            map_transaction,
        )?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn flag_suspected_duplicate(&self, id: Uuid, other_id: Uuid) -> Result<()> {
        let txn = self
            .get_transaction(id)?
            .ok_or_else(|| StorageError::NotFound(format!("transaction {id}")))?;
        if txn.suspected_duplicate_of == Some(other_id) {
            return Ok(());
        }
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE transactions
             SET suspected_duplicate_of = ?1, updated_at = ?2, device_id = ?3
             WHERE id = ?4",
            rusqlite::params![
                other_id.to_string(),
                hlc.to_string(),
                self.device_id(),
                id.to_string()
            ],
        )?;
        self.append_op(
            &tx,
            txn.ledger_id,
            &hlc,
            "transaction",
            id,
            "patch",
            &serde_json::json!({ "suspected_duplicate_of": other_id }),
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Apply a category (the rules engine's only write). Idempotent.
    pub fn set_transaction_category(&self, id: Uuid, category_id: Uuid) -> Result<()> {
        let txn = self
            .get_transaction(id)?
            .ok_or_else(|| StorageError::NotFound(format!("transaction {id}")))?;
        if txn.category_id == Some(category_id) {
            return Ok(());
        }
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE transactions SET category_id = ?1, updated_at = ?2, device_id = ?3
             WHERE id = ?4",
            rusqlite::params![
                category_id.to_string(),
                hlc.to_string(),
                self.device_id(),
                id.to_string()
            ],
        )?;
        self.append_op(
            &tx,
            txn.ledger_id,
            &hlc,
            "transaction",
            id,
            "patch",
            &serde_json::json!({ "category_id": category_id }),
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Classify a transaction as personal or business (or clear it). Idempotent.
    pub fn set_transaction_scope(&self, id: Uuid, scope: Option<ExpenseScope>) -> Result<()> {
        let txn = self
            .get_transaction(id)?
            .ok_or_else(|| StorageError::NotFound(format!("transaction {id}")))?;
        if txn.scope == scope {
            return Ok(());
        }
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE transactions SET scope = ?1, updated_at = ?2, device_id = ?3
             WHERE id = ?4",
            rusqlite::params![
                scope.map(|s| s.as_str()),
                hlc.to_string(),
                self.device_id(),
                id.to_string()
            ],
        )?;
        self.append_op(
            &tx,
            txn.ledger_id,
            &hlc,
            "transaction",
            id,
            "patch",
            &serde_json::json!({ "scope": scope.map(|s| s.as_str()) }),
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Stamp `reported_at` on every confirmed business expense in the date range
    /// that has not been sent to the accountant yet. Returns the number stamped.
    pub fn mark_business_reported(&self, ledger_id: Uuid, from: &str, to: &str) -> Result<usize> {
        let ids: Vec<Uuid> = {
            let mut stmt = self.conn().prepare(
                "SELECT id FROM transactions
                 WHERE ledger_id = ?1 AND scope = 'business' AND amount_minor < 0
                   AND status = 'confirmed' AND deleted_at IS NULL
                   AND merged_into_id IS NULL AND transfer_group_id IS NULL
                   AND occurred_date BETWEEN ?2 AND ?3 AND reported_at IS NULL",
            )?;
            let rows = stmt
                .query_map(rusqlite::params![ledger_id.to_string(), from, to], |row| {
                    crate::repo::get_uuid(row, "id")
                })?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };

        let mut marked = 0;
        for id in ids {
            let hlc = self.next_hlc()?;
            let reported_at = now_utc();
            let tx = self.conn().unchecked_transaction()?;
            let changed = tx.execute(
                "UPDATE transactions SET reported_at = ?1, updated_at = ?1, device_id = ?2
                 WHERE id = ?3 AND reported_at IS NULL",
                rusqlite::params![reported_at, self.device_id(), id.to_string()],
            )?;
            if changed > 0 {
                self.append_op(
                    &tx,
                    ledger_id,
                    &hlc,
                    "transaction",
                    id,
                    "patch",
                    &serde_json::json!({ "reported_at": reported_at }),
                )?;
                marked += 1;
            }
            tx.commit()?;
        }
        Ok(marked)
    }
}

fn opt_text(value: Option<String>) -> rusqlite::types::Value {
    match value {
        Some(text) => rusqlite::types::Value::Text(text),
        None => rusqlite::types::Value::Null,
    }
}

fn like_pattern(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut escaped = String::with_capacity(trimmed.len() + 2);
    escaped.push('%');
    for ch in trimmed.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped.push('%');
    Some(escaped)
}

/// `ORDER BY` body from the allowlisted sort key/direction (`TxnSort`/`TxnOrder`).
fn txn_order_sql(sort: TxnSort, order: TxnOrder) -> &'static str {
    match (sort, order) {
        (TxnSort::Date, TxnOrder::Desc) => "t.occurred_at DESC, t.id DESC",
        (TxnSort::Date, TxnOrder::Asc) => "t.occurred_at ASC, t.id ASC",
        (TxnSort::Amount, TxnOrder::Desc) => {
            "ABS(t.base_amount_minor) DESC, t.occurred_at DESC, t.id DESC"
        }
        (TxnSort::Amount, TxnOrder::Asc) => {
            "ABS(t.base_amount_minor) ASC, t.occurred_at ASC, t.id ASC"
        }
    }
}

/// `WHERE` body shared by `query_transactions` and `count_transactions`.
/// Placeholders ?1..?11; `?2` is 0 = live rows, 1 = merged rows, 2 = trash.
fn txn_filter_sql() -> &'static str {
    "t.ledger_id = ?1
     AND ((?2 = 1 AND t.merged_into_id IS NOT NULL)
          OR (?2 = 0 AND t.deleted_at IS NULL AND t.merged_into_id IS NULL)
          OR (?2 = 2 AND t.deleted_at IS NOT NULL AND t.merged_into_id IS NULL))
     AND (?3 IS NULL OR t.status = ?3)
     AND (?4 IS NULL OR t.account_id = ?4)
     AND (?5 IS NULL OR t.category_id = ?5)
     AND (?6 = 0 OR t.category_id IS NULL)
     AND (?7 IS NULL OR t.scope = ?7)
     AND (?8 IS NULL OR t.occurred_date >= ?8)
     AND (?9 IS NULL OR t.occurred_date <= ?9)
     AND (?10 IS NULL OR t.note LIKE ?10 ESCAPE '\\' OR t.business_party LIKE ?10 ESCAPE '\\'
          OR t.invoice_number LIKE ?10 ESCAPE '\\' OR t.external_ref LIKE ?10 ESCAPE '\\'
          OR EXISTS (SELECT 1 FROM categories c WHERE c.id = t.category_id AND c.name LIKE ?10 ESCAPE '\\')
          OR EXISTS (SELECT 1 FROM accounts a WHERE a.id = t.account_id AND a.name LIKE ?10 ESCAPE '\\'))
     AND (?11 = 0 OR EXISTS (
           SELECT 1 FROM receipt_images ri
           WHERE ri.transaction_id = t.id AND ri.deleted_at IS NULL))"
}

fn txn_filter_params(ledger_id: Uuid, query: &TxnQuery) -> Vec<rusqlite::types::Value> {
    use rusqlite::types::Value;
    let list_mode = if query.merged {
        1
    } else if query.trashed {
        2
    } else {
        0
    };
    vec![
        Value::Text(ledger_id.to_string()),
        Value::Integer(list_mode),
        opt_text(query.status.map(|s| s.as_str().to_string())),
        opt_text(query.account_id.map(|v| v.to_string())),
        opt_text(query.category_id.map(|v| v.to_string())),
        Value::Integer(i64::from(query.uncategorized)),
        opt_text(query.scope.map(|s| s.as_str().to_string())),
        opt_text(query.from_date.clone()),
        opt_text(query.to_date.clone()),
        opt_text(query.text.as_deref().and_then(like_pattern)),
        Value::Integer(i64::from(query.has_image)),
    ]
}

fn map_insert_error(err: rusqlite::Error) -> StorageError {
    let message = err.to_string();
    if message.contains("UNIQUE constraint failed") {
        StorageError::Duplicate(message)
    } else {
        StorageError::Sqlite(err)
    }
}

/// Combine structured details when two transactions are merged, keeping the
/// line items / fields / raw texts from both sides without duplicates.
fn merge_details(a: Option<&str>, b: Option<&str>) -> Option<String> {
    let parse = |raw: Option<&str>| -> TransactionDetails {
        raw.and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default()
    };
    let mut merged = parse(a);
    let other = parse(b);
    if merged.kind.is_none() {
        merged.kind = other.kind;
    }
    if merged.source.is_none() {
        merged.source = other.source;
    }
    for item in other.items {
        if !merged.items.iter().any(|existing| existing == &item) {
            merged.items.push(item);
        }
    }
    for field in other.fields {
        if !merged.fields.iter().any(|existing| existing == &field) {
            merged.fields.push(field);
        }
    }
    match (merged.raw_text.take(), other.raw_text) {
        (Some(left), Some(right)) if !left.is_empty() && !right.is_empty() && left != right => {
            merged.raw_text = Some(format!("{left}\n---\n{right}"));
        }
        (Some(left), Some(right)) => {
            merged.raw_text = Some(if left.len() >= right.len() {
                left
            } else {
                right
            })
        }
        (Some(left), None) => merged.raw_text = Some(left),
        (None, Some(right)) => merged.raw_text = Some(right),
        (None, None) => {}
    }
    if merged.is_empty() {
        None
    } else {
        serde_json::to_string(&merged).ok()
    }
}

fn union_sources(a: &str, b: &str) -> Value {
    let parse =
        |s: &str| -> Vec<Value> { serde_json::from_str::<Vec<Value>>(s).unwrap_or_default() };
    let mut items = parse(a);
    for item in parse(b) {
        if !items.iter().any(|existing| existing == &item) {
            items.push(item);
        }
    }
    Value::Array(items)
}

fn map_transaction(row: &Row<'_>) -> rusqlite::Result<Transaction> {
    let status: String = row.get("status")?;
    let source: String = row.get("source")?;
    let channel: Option<String> = row.get("channel")?;
    let scope: Option<String> = row.get("scope")?;
    let reimbursable: i64 = row.get("reimbursable")?;
    Ok(Transaction {
        id: crate::repo::get_uuid(row, "id")?,
        ledger_id: crate::repo::get_uuid(row, "ledger_id")?,
        account_id: crate::repo::get_uuid(row, "account_id")?,
        amount_minor: row.get("amount_minor")?,
        currency: row.get("currency")?,
        base_amount_minor: row
            .get::<_, Option<i64>>("base_amount_minor")?
            .unwrap_or_else(|| row.get::<_, i64>("amount_minor").unwrap_or(0)),
        fx_rate_num: row.get("fx_rate_num")?,
        fx_rate_den: row.get("fx_rate_den")?,
        scope: match scope {
            Some(raw) => Some(crate::repo::parse_enum(&raw, "transaction.scope")?),
            None => None,
        },
        business_party: row.get("business_party")?,
        invoice_number: row.get("invoice_number")?,
        vat_minor: row.get("vat_minor")?,
        reimbursable: reimbursable != 0,
        reported_at: row.get("reported_at")?,
        occurred_at: row.get("occurred_at")?,
        occurred_date: row.get("occurred_date")?,
        category_id: crate::repo::get_opt_uuid(row, "category_id")?,
        merchant_id: crate::repo::get_opt_uuid(row, "merchant_id")?,
        note: row.get("note")?,
        details_json: row.get("details_json")?,
        status: crate::repo::parse_enum(&status, "transaction.status")?,
        source: crate::repo::parse_enum(&source, "transaction.source")?,
        sources_json: row.get("sources_json")?,
        channel: match channel {
            Some(raw) => Some(crate::repo::parse_enum(&raw, "transaction.channel")?),
            None => None,
        },
        external_ref: row.get("external_ref")?,
        balance_after_minor: row.get("balance_after_minor")?,
        transfer_group_id: crate::repo::get_opt_uuid(row, "transfer_group_id")?,
        suspected_duplicate_of: crate::repo::get_opt_uuid(row, "suspected_duplicate_of")?,
        merged_into_id: crate::repo::get_opt_uuid(row, "merged_into_id")?,
        raw_event_id: crate::repo::get_opt_uuid(row, "raw_event_id")?,
        import_batch_id: crate::repo::get_opt_uuid(row, "import_batch_id")?,
        payment_instrument_id: crate::repo::get_opt_uuid(row, "payment_instrument_id")?,
        goal_id: crate::repo::get_opt_uuid(row, "goal_id")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
        device_id: row.get("device_id")?,
        deleted_at: row.get("deleted_at")?,
    })
}
