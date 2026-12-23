//! Encrypted backup / restore (plan-v3 §5).
//!
//! The backup password is **separate** from the SQLCipher key: a backup must
//! restore on a clean machine even if the original database key is gone.

mod dump;
pub mod error;
pub mod format;

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use xu_domain::timeutil::now_utc;
use xu_storage::Db;

use crate::dump::TableDump;
pub use crate::error::{BackupError, Result};
pub use crate::format::{
    BackupHeader, BackupManifest, FORMAT_VERSION, MIN_PASSWORD_LEN, TableSummary,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RestoreReport {
    pub manifest: BackupManifest,
    pub rows_inserted: u64,
    pub tables: Vec<(String, u64)>,
    /// `None` when the backup has no totals to compare; otherwise whether the
    /// restored balances match the backup.
    pub totals_match: Option<bool>,
    pub computed_totals_minor: Vec<(String, i64)>,
}

#[derive(Clone, Debug)]
struct PayloadLine {
    table: String,
    row: serde_json::Value,
}

pub fn create_backup(db: &Db, password: &str, out: &Path) -> Result<BackupManifest> {
    if password.chars().count() < MIN_PASSWORD_LEN {
        return Err(BackupError::WeakPassword(MIN_PASSWORD_LEN));
    }
    let integrity = db.integrity_check()?;
    if integrity != "ok" {
        return Err(BackupError::Corrupted(format!(
            "database integrity check failed: {integrity}"
        )));
    }

    let dumps = dump::dump_tables(db.conn())?;
    let (plaintext, summaries) = encode_payload(&dumps)?;

    let totals = totals_minor(db)?;
    let transaction_count: i64 = db.conn().query_row(
        "SELECT count(*) FROM transactions WHERE deleted_at IS NULL",
        [],
        |row| row.get(0),
    )?;
    let pending_count: i64 = db.conn().query_row(
        "SELECT count(*) FROM transactions WHERE status = 'pending' AND deleted_at IS NULL",
        [],
        |row| row.get(0),
    )?;

    let schema_version: i64 = db
        .conn()
        .query_row("PRAGMA user_version", [], |row| row.get(0))?;

    let manifest = BackupManifest {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        schema_version,
        created_at: now_utc(),
        device_id: db.device_id().to_string(),
        tables: summaries,
        totals_minor: totals,
        transaction_count,
        pending_count,
    };

    let compressed = zstd::encode_all(plaintext.as_bytes(), 9)
        .map_err(|e| BackupError::Other(format!("zstd: {e}")))?;
    let header = format::write_backup_file(out, password, &compressed, manifest.clone())?;

    // Record freshness for the "backup older than 7 days" warning.
    db.conn().execute(
        "INSERT INTO app_meta (key, value) VALUES ('last_backup_at', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [&header.created_at],
    )?;
    db.conn().execute(
        "INSERT INTO app_meta (key, value) VALUES ('last_backup_file', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [out.to_string_lossy().to_string()],
    )?;

    Ok(manifest)
}

/// Decrypts and validates a backup without touching any database.
pub fn verify_backup(path: &Path, password: &str) -> Result<BackupManifest> {
    let (header, text) = format::read_payload(path, password)?;
    validate_payload(&header.manifest, &text)?;
    Ok(header.manifest)
}

/// Restores a backup into `db`, replacing all business data. The target should
/// be a freshly created database; every allowlisted table is cleared first, and
/// the target machine keeps its own `device_id`.
pub fn restore_backup(path: &Path, password: &str, db: &Db) -> Result<RestoreReport> {
    let (header, text) = format::read_payload(path, password)?;
    if header.schema_version > xu_domain::SCHEMA_VERSION {
        return Err(BackupError::Other(format!(
            "backup schema {} is newer than this app ({})",
            header.schema_version,
            xu_domain::SCHEMA_VERSION
        )));
    }
    let lines = validate_payload(&header.manifest, &text)?;

    let tx = db.conn().unchecked_transaction()?;
    tx.pragma_update(None, "defer_foreign_keys", true)?;
    dump::clear_tables(&tx)?;

    let mut table_counts: BTreeMap<String, u64> = BTreeMap::new();
    for line in &lines {
        dump::insert_row(&tx, &line.table, &line.row)?;
        *table_counts.entry(line.table.clone()).or_insert(0) += 1;
    }
    tx.commit()?;

    // The in-memory HLC clock was seeded at open time; restored op-log rows may
    // be newer.
    db.reset_clock()?;

    let computed_totals = totals_minor(db)?;
    let totals_match = if header.manifest.totals_minor.is_empty() {
        None
    } else {
        Some(computed_totals == header.manifest.totals_minor)
    };

    let tables = header
        .manifest
        .tables
        .iter()
        .map(|summary| {
            (
                summary.name.clone(),
                table_counts.get(&summary.name).copied().unwrap_or(0),
            )
        })
        .collect();

    let rows_inserted = table_counts.values().sum();
    Ok(RestoreReport {
        manifest: header.manifest,
        rows_inserted,
        tables,
        totals_match,
        computed_totals_minor: computed_totals,
    })
}

/// `true` if the last backup is older than `days` (or never created).
pub fn backup_is_stale(db: &Db, days: i64) -> Result<bool> {
    use time::Duration;
    use xu_domain::timeutil::parse_datetime;

    let last: Option<String> = db
        .conn()
        .query_row(
            "SELECT value FROM app_meta WHERE key = 'last_backup_at'",
            [],
            |row| row.get(0),
        )
        .ok();
    let Some(last) = last else {
        return Ok(true);
    };
    let Ok(last) = parse_datetime(&last) else {
        return Ok(true);
    };
    Ok(time::OffsetDateTime::now_utc() - last > Duration::days(days))
}

fn encode_payload(dumps: &[TableDump]) -> Result<(String, Vec<TableSummary>)> {
    let mut lines = Vec::new();
    let mut summaries = Vec::with_capacity(dumps.len());
    for dump in dumps {
        let mut hasher = Sha256::new();
        for row in &dump.rows {
            let line = format!("{{\"t\":\"{}\",\"r\":{}}}", dump.name, row);
            hasher.update(line.as_bytes());
            hasher.update(b"\n");
            lines.push(line);
        }
        summaries.push(TableSummary {
            name: dump.name.to_string(),
            rows: dump.rows.len() as u64,
            sha256: format::to_hex(&hasher.finalize()),
        });
    }
    Ok((lines.join("\n"), summaries))
}

fn validate_payload(manifest: &BackupManifest, text: &str) -> Result<Vec<PayloadLine>> {
    let mut hashers: BTreeMap<&str, Sha256> = manifest
        .tables
        .iter()
        .map(|summary| (summary.name.as_str(), Sha256::new()))
        .collect();
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    let mut lines = Vec::new();

    for line in text.lines().filter(|line| !line.is_empty()) {
        #[derive(Deserialize)]
        struct Wrapper {
            t: String,
            r: serde_json::Value,
        }
        let wrapper: Wrapper = serde_json::from_str(line)?;
        if !dump::TABLES.contains(&wrapper.t.as_str()) {
            return Err(BackupError::Corrupted(format!(
                "unknown table {:?} in payload",
                wrapper.t
            )));
        }
        let hasher = hashers
            .get_mut(wrapper.t.as_str())
            .ok_or_else(|| BackupError::Corrupted("table missing from manifest".into()))?;
        hasher.update(line.as_bytes());
        hasher.update(b"\n");
        *counts.entry(wrapper.t.clone()).or_insert(0) += 1;
        lines.push(PayloadLine {
            table: wrapper.t,
            row: wrapper.r,
        });
    }

    for summary in &manifest.tables {
        let actual_rows = counts.get(&summary.name).copied().unwrap_or(0);
        if actual_rows != summary.rows {
            return Err(BackupError::Corrupted(format!(
                "table {} has {actual_rows} rows, expected {}",
                summary.name, summary.rows
            )));
        }
        let digest = hashers
            .remove(summary.name.as_str())
            .ok_or_else(|| BackupError::Corrupted("table missing from manifest".into()))?;
        let actual = format::to_hex(&digest.finalize());
        if actual != summary.sha256 {
            return Err(BackupError::Corrupted(format!(
                "table {} checksum mismatch",
                summary.name
            )));
        }
    }

    Ok(lines)
}

fn totals_minor(db: &Db) -> Result<Vec<(String, i64)>> {
    let mut stmt = db.conn().prepare(
        "SELECT a.currency,
                SUM(a.opening_balance_minor + COALESCE((
                  SELECT SUM(CASE WHEN a.currency = 'VND'
                                  THEN COALESCE(t.base_amount_minor, t.amount_minor)
                                  ELSE t.amount_minor END)
                  FROM transactions t
                  WHERE t.account_id = a.id AND t.status = 'confirmed'
                    AND t.deleted_at IS NULL AND t.merged_into_id IS NULL
                ), 0))
         FROM accounts a
         WHERE a.deleted_at IS NULL AND a.is_archived = 0
         GROUP BY a.currency
         ORDER BY a.currency",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xu_domain::account::AccountType;
    use xu_domain::transaction::Status;
    use xu_storage::{NewAccount, NewTransaction};

    fn seeded(dir: &Path) -> Db {
        let db = Db::open(dir.join("xu.db"), &xu_storage::generate_key_hex()).unwrap();
        let ledger = db.default_ledger().unwrap().unwrap();
        let account = db
            .create_account(ledger.id, NewAccount::new("MB", AccountType::Bank, "VND"))
            .unwrap();
        db.create_transaction(
            ledger.id,
            NewTransaction::new(account.id, -45_000)
                .occurred_date("2026-12-12")
                .status(Status::Confirmed)
                .note("Cà phê"),
        )
        .unwrap();
        db.create_transaction(
            ledger.id,
            NewTransaction::new(account.id, 1_000_000)
                .occurred_date("2026-12-13")
                .status(Status::Confirmed),
        )
        .unwrap();
        db
    }

    #[test]
    fn roundtrip_restores_balances_and_rows() {
        let dir = tempfile::tempdir().unwrap();
        let db = seeded(dir.path());
        let file = dir.path().join("test.xubk");
        let password = "correct horse battery staple";

        let manifest = create_backup(&db, password, &file).unwrap();
        assert_eq!(manifest.transaction_count, 2);
        assert!(
            manifest
                .totals_minor
                .contains(&("VND".to_string(), 955_000))
        );

        let verified = verify_backup(&file, password).unwrap();
        assert_eq!(verified.transaction_count, 2);

        let fresh = Db::open(
            dir.path().join("restored.db"),
            &xu_storage::generate_key_hex(),
        )
        .unwrap();
        let local_device = fresh.device_id().to_string();
        let report = restore_backup(&file, password, &fresh).unwrap();
        assert!(report.rows_inserted > 0);
        assert_eq!(report.totals_match, Some(true));

        // The destination keeps its own identity; the source's `device_id` is
        // deliberately not restored.
        let restored_device: String = fresh
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = 'device_id'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(restored_device, local_device);

        let ledger = fresh.default_ledger().unwrap().unwrap();
        assert_eq!(
            fresh
                .query_transactions(ledger.id, &Default::default())
                .unwrap()
                .len(),
            2
        );
        let accounts = fresh.list_accounts(ledger.id, false).unwrap();
        assert_eq!(accounts.len(), 1);
        assert_eq!(fresh.account_balance(accounts[0].id).unwrap(), 955_000);
    }

    #[test]
    fn restore_keeps_receipt_image_blobs() {
        let dir = tempfile::tempdir().unwrap();
        let db = seeded(dir.path());
        let ledger = db.default_ledger().unwrap().unwrap();
        let txn = db
            .query_transactions(ledger.id, &Default::default())
            .unwrap()
            .into_iter()
            .next()
            .unwrap();
        let bytes = b"RIFF\x10\x00\x00\x00WEBPVP8 fake-image-bytes";
        db.create_receipt_image(ledger.id, txn.id, "image/webp", 640, 480, bytes)
            .unwrap();

        let file = dir.path().join("image.xubk");
        create_backup(&db, "password-1234", &file).unwrap();

        let fresh = Db::open(
            dir.path().join("restored-image.db"),
            &xu_storage::generate_key_hex(),
        )
        .unwrap();
        restore_backup(&file, "password-1234", &fresh).unwrap();
        let fresh_ledger = fresh.default_ledger().unwrap().unwrap();

        let restored = fresh
            .get_receipt_image(fresh_ledger.id, txn.id)
            .unwrap()
            .expect("restored image row");
        assert_eq!(restored.info.mime, "image/webp");
        assert_eq!((restored.info.width, restored.info.height), (640, 480));
        assert_eq!(restored.data, bytes);
        assert!(fresh
            .receipt_image_transaction_ids(fresh_ledger.id)
            .unwrap()
            .contains(&txn.id));
    }

    #[test]
    fn wrong_password_and_tampering_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let db = seeded(dir.path());
        let file = dir.path().join("test.xubk");
        create_backup(&db, "password-1234", &file).unwrap();

        assert!(matches!(
            verify_backup(&file, "password-9999"),
            Err(BackupError::Authentication)
        ));

        let mut bytes = std::fs::read(&file).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0x01;
        std::fs::write(&file, &bytes).unwrap();
        assert!(matches!(
            verify_backup(&file, "password-1234"),
            Err(BackupError::Corrupted(_)) | Err(BackupError::Authentication)
        ));
    }

    #[test]
    fn short_password_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let db = seeded(dir.path());
        let file = dir.path().join("x.xubk");
        assert!(matches!(
            create_backup(&db, "short", &file),
            Err(BackupError::WeakPassword(_))
        ));
    }

    #[test]
    fn stale_backup_warning() {
        let dir = tempfile::tempdir().unwrap();
        let db = seeded(dir.path());
        assert!(backup_is_stale(&db, 7).unwrap());
        create_backup(&db, "password-1234", dir.path().join("a.xubk").as_path()).unwrap();
        assert!(!backup_is_stale(&db, 7).unwrap());
    }
}
