use rusqlite::OptionalExtension;
use uuid::Uuid;
use xu_domain::account::{Account, AccountType};
use xu_domain::money::Currency;
use xu_domain::timeutil::{now_utc, parse_date};

use crate::db::Db;
use crate::error::{Result, StorageError};
use crate::repo::to_json;

#[derive(Clone, Debug)]
pub struct NewAccount {
    pub name: String,
    pub account_type: AccountType,
    pub currency: String,
    pub opening_balance_minor: i64,
    pub opening_date: String,
    pub institution: Option<String>,
    pub last4: Option<String>,
}

impl NewAccount {
    pub fn new(
        name: impl Into<String>,
        account_type: AccountType,
        currency: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            account_type,
            currency: currency.into(),
            opening_balance_minor: 0,
            opening_date: "1970-01-01".to_string(),
            institution: None,
            last4: None,
        }
    }
}

const ACCOUNT_COLS: &str =
    "id, ledger_id, name, type, currency, opening_balance_minor, opening_date,
     institution, last4, is_archived, created_at, updated_at, device_id, deleted_at";

impl Db {
    pub fn create_account(&self, ledger_id: Uuid, new: NewAccount) -> Result<Account> {
        let currency = Currency::new(&new.currency)?;
        let opening_date = xu_domain::timeutil::date_to_string(parse_date(&new.opening_date)?);

        let account = Account {
            id: Uuid::now_v7(),
            ledger_id,
            name: new.name,
            account_type: new.account_type,
            currency: currency.code().to_string(),
            opening_balance_minor: new.opening_balance_minor,
            opening_date,
            institution: new.institution,
            last4: new.last4,
            is_archived: false,
            created_at: now_utc(),
            updated_at: String::new(),
            device_id: self.device_id().to_string(),
            deleted_at: None,
        };

        let hlc = self.next_hlc()?;
        let account = Account {
            updated_at: hlc.to_string(),
            ..account
        };

        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "INSERT INTO accounts
               (id, ledger_id, name, type, currency, opening_balance_minor, opening_date,
                institution, last4, is_archived, created_at, updated_at, device_id, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            rusqlite::params![
                account.id.to_string(),
                account.ledger_id.to_string(),
                account.name,
                account.account_type.as_str(),
                account.currency,
                account.opening_balance_minor,
                account.opening_date,
                account.institution,
                account.last4,
                account.is_archived as i64,
                account.created_at,
                account.updated_at,
                account.device_id,
                account.deleted_at,
            ],
        )?;
        self.append_op(
            &tx,
            ledger_id,
            &hlc,
            "account",
            account.id,
            "create",
            &to_json(&account)?,
        )?;
        tx.commit()?;
        Ok(account)
    }

    /// Edit the user-managed metadata of an account. Currency is immutable
    /// (changing it would silently re-label every stored transaction).
    pub fn update_account(
        &self,
        id: Uuid,
        name: &str,
        account_type: AccountType,
        opening_balance_minor: i64,
        opening_date: &str,
        institution: Option<String>,
        last4: Option<String>,
    ) -> Result<Account> {
        let existing = self
            .get_account(id)?
            .filter(|account| account.deleted_at.is_none())
            .ok_or_else(|| StorageError::NotFound(format!("account {id}")))?;
        let name = name.trim();
        if name.is_empty() {
            return Err(StorageError::Other("tên tài khoản không được rỗng".into()));
        }
        let opening_date = xu_domain::timeutil::date_to_string(parse_date(opening_date)?);
        let institution = institution.filter(|value| !value.trim().is_empty());
        let last4 = last4.filter(|value| !value.trim().is_empty());
        let hlc = self.next_hlc()?;
        let updated_at = hlc.to_string();
        let tx = self.conn().unchecked_transaction()?;
        tx.execute(
            "UPDATE accounts
             SET name = ?1, type = ?2, opening_balance_minor = ?3, opening_date = ?4,
                 institution = ?5, last4 = ?6, updated_at = ?7, device_id = ?8
             WHERE id = ?9 AND deleted_at IS NULL",
            rusqlite::params![
                name,
                account_type.as_str(),
                opening_balance_minor,
                opening_date,
                institution,
                last4,
                updated_at,
                self.device_id(),
                id.to_string(),
            ],
        )?;
        self.append_op(
            &tx,
            existing.ledger_id,
            &hlc,
            "account",
            id,
            "patch",
            &serde_json::json!({
                "name": name,
                "type": account_type.as_str(),
                "opening_balance_minor": opening_balance_minor,
                "opening_date": opening_date,
                "institution": institution,
                "last4": last4,
            }),
        )?;
        tx.commit()?;
        let mut account = existing;
        account.name = name.to_string();
        account.account_type = account_type;
        account.opening_balance_minor = opening_balance_minor;
        account.opening_date = opening_date;
        account.institution = institution;
        account.last4 = last4;
        account.updated_at = updated_at;
        account.device_id = self.device_id().to_string();
        Ok(account)
    }

    pub fn get_account(&self, id: Uuid) -> Result<Option<Account>> {
        let sql = format!("SELECT {ACCOUNT_COLS} FROM accounts WHERE id = ?1");
        Ok(self
            .conn()
            .query_row(&sql, [id.to_string()], map_account)
            .optional()?)
    }

    pub fn list_accounts(&self, ledger_id: Uuid, include_archived: bool) -> Result<Vec<Account>> {
        let sql = format!(
            "SELECT {ACCOUNT_COLS} FROM accounts
             WHERE ledger_id = ?1 AND deleted_at IS NULL
               AND (?2 = 1 OR is_archived = 0)
             ORDER BY created_at, name"
        );
        let mut stmt = self.conn().prepare(&sql)?;
        let rows = stmt.query_map(
            rusqlite::params![ledger_id.to_string(), include_archived as i64],
            map_account,
        )?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    /// `opening_balance + SUM(confirmed, non-deleted)` in minor units.
    pub fn account_balance(&self, account_id: Uuid) -> Result<i64> {
        let account = self
            .get_account(account_id)?
            .ok_or_else(|| StorageError::NotFound(format!("account {account_id}")))?;
        // Balances are kept in the account's own currency: VND accounts sum
        // the converted VND base (foreign-original charges on a VND card);
        // foreign accounts sum their original-currency amounts.
        let sql = if account.currency == Currency::VND {
            "SELECT COALESCE(SUM(base_amount_minor), 0) FROM transactions
             WHERE account_id = ?1 AND status = 'confirmed' AND deleted_at IS NULL"
        } else {
            "SELECT COALESCE(SUM(amount_minor), 0) FROM transactions
             WHERE account_id = ?1 AND status = 'confirmed' AND deleted_at IS NULL"
        };
        let sum: i64 = self
            .conn()
            .query_row(sql, [account_id.to_string()], |row| row.get(0))?;
        Ok(account.opening_balance_minor + sum)
    }

    pub fn archive_account(&self, account_id: Uuid, archived: bool) -> Result<()> {
        let hlc = self.next_hlc()?;
        let tx = self.conn().unchecked_transaction()?;
        let changed = tx.execute(
            "UPDATE accounts SET is_archived = ?1, updated_at = ?2,
               device_id = ?3 WHERE id = ?4 AND deleted_at IS NULL",
            rusqlite::params![
                archived as i64,
                hlc.to_string(),
                self.device_id(),
                account_id.to_string()
            ],
        )?;
        if changed == 0 {
            return Err(StorageError::NotFound(format!("account {account_id}")));
        }
        self.append_op(
            &tx,
            ledger_of_account(&tx, account_id)?,
            &hlc,
            "account",
            account_id,
            "patch",
            &serde_json::json!({ "is_archived": archived }),
        )?;
        tx.commit()?;
        Ok(())
    }
}

pub(crate) fn ledger_of_account(conn: &rusqlite::Connection, account_id: Uuid) -> Result<Uuid> {
    let raw: String = conn.query_row(
        "SELECT ledger_id FROM accounts WHERE id = ?1",
        [account_id.to_string()],
        |row| row.get(0),
    )?;
    Uuid::parse_str(&raw).map_err(|e| StorageError::Other(e.to_string()))
}

fn map_account(row: &rusqlite::Row<'_>) -> rusqlite::Result<Account> {
    let account_type: String = row.get("type")?;
    Ok(Account {
        id: crate::repo::get_uuid(row, "id")?,
        ledger_id: crate::repo::get_uuid(row, "ledger_id")?,
        name: row.get("name")?,
        account_type: crate::repo::parse_enum(&account_type, "account.type")?,
        currency: row.get("currency")?,
        opening_balance_minor: row.get("opening_balance_minor")?,
        opening_date: row.get("opening_date")?,
        institution: row.get("institution")?,
        last4: row.get("last4")?,
        is_archived: row.get::<_, i64>("is_archived")? != 0,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
        device_id: row.get("device_id")?,
        deleted_at: row.get("deleted_at")?,
    })
}
