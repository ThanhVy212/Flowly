use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;
use xu_domain::OPLOG_FORMAT_VERSION;
use xu_domain::SCHEMA_VERSION;
use xu_domain::hlc::{Hlc, HlcClock, now_micros};
use xu_domain::timeutil::now_utc;

use crate::error::{Result, StorageError};
use crate::migrations;

/// Hex length of the raw 32-byte SQLCipher key.
pub const KEY_HEX_LEN: usize = 64;

const DEVICE_ID_META_KEY: &str = "device_id";

/// Thin wrapper over a SQLCipher connection plus the pieces needed for the
/// sync-ready write path (device id, monotonic HLC, append-only op-log).
pub struct Db {
    conn: Connection,
    device_id: String,
    clock: Mutex<HlcClock>,
}

impl Db {
    /// Open (or create) the database. `key_hex` is 64 hex characters (32 bytes).
    ///
    /// When the file is at an older schema version, an encrypted snapshot is
    /// written next to it under `backups/pre-migrate-v{from}-to-v{to}-*.db`
    /// before any migration runs. If that snapshot cannot be created and
    /// verified, the open fails and the database is left untouched.
    pub fn open(path: impl AsRef<Path>, key_hex: &str) -> Result<Self> {
        let path = path.as_ref();
        let conn = Connection::open(path)?;
        Self::init(conn, key_hex, Some(path))
    }

    pub fn open_in_memory(key_hex: &str) -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn, key_hex, None)
    }

    fn init(conn: Connection, key_hex: &str, path: Option<&Path>) -> Result<Self> {
        let key_hex = key_hex.trim();
        if key_hex.len() != KEY_HEX_LEN || !key_hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(StorageError::InvalidKey);
        }
        // Raw key form: no KDF on every open. The key itself is derived/wrapped
        // outside the DB (Argon2id + Credential Manager, plan-v3 §2.4).
        conn.execute_batch(&key_pragma(key_hex))?;

        if cfg!(feature = "sqlcipher") {
            let cipher: Option<String> = conn
                .query_row("PRAGMA cipher_version", [], |row| row.get(0))
                .optional()?;
            if cipher.as_deref().unwrap_or("").trim().is_empty() {
                return Err(StorageError::NotEncrypted);
            }
        }

        // Force the key check before anything that reads the file. `PRAGMA key`
        // itself does not verify the key; the first read does (wrong key ->
        // "file is not a database").
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| {
            row.get::<_, i64>(0)
        })
        .map_err(map_key_error)?;

        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;
             PRAGMA synchronous = NORMAL;",
        )?;
        // WAL on files; in-memory silently stays 'memory'.
        conn.pragma_update(None, "journal_mode", "WAL")?;

        let current_version = migrations::current_version(&conn)?;
        let latest_version = migrations::latest_version();
        if current_version > 0 && current_version < latest_version {
            snapshot_before_migration(&conn, path, key_hex, current_version, latest_version)?;
        }

        migrations::apply(&conn)?;

        let device_id = ensure_device_id(&conn)?;
        let last_hlc = conn
            .query_row(
                "SELECT hlc FROM op_log ORDER BY hlc DESC LIMIT 1",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .and_then(|s| Hlc::parse(&s).ok());

        let db = Self {
            conn,
            clock: Mutex::new(HlcClock::new(device_id.clone(), last_hlc)),
            device_id,
        };
        db.ensure_seeded()?;
        Ok(db)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    /// Next strictly-increasing HLC for this device.
    pub fn next_hlc(&self) -> Result<Hlc> {
        let mut clock = self
            .clock
            .lock()
            .map_err(|_| StorageError::Other("HLC clock poisoned".into()))?;
        Ok(clock.tick_at(now_micros())?)
    }

    /// Re-reads the newest op-log HLC. Call after restoring a backup so the
    /// in-memory clock cannot go backwards.
    pub fn reset_clock(&self) -> Result<()> {
        let last_hlc = self
            .conn
            .query_row(
                "SELECT hlc FROM op_log ORDER BY hlc DESC LIMIT 1",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .and_then(|s| Hlc::parse(&s).ok());
        let mut clock = self
            .clock
            .lock()
            .map_err(|_| StorageError::Other("HLC clock poisoned".into()))?;
        *clock = HlcClock::new(self.device_id.clone(), last_hlc);
        Ok(())
    }

    /// Append an op to the op-log. Must be called inside the same transaction as
    /// the corresponding state change (plan-v3 §3.1).
    pub(crate) fn append_op(
        &self,
        conn: &Connection,
        ledger_id: Uuid,
        hlc: &Hlc,
        entity: &str,
        entity_id: Uuid,
        op: &str,
        payload: &serde_json::Value,
    ) -> Result<()> {
        let seq: i64 = conn.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM op_log WHERE device_id = ?1",
            [&self.device_id],
            |row| row.get(0),
        )?;
        conn.execute(
            "INSERT INTO op_log
               (id, ledger_id, device_id, seq, hlc, schema_version, oplog_format_version,
                entity, entity_id, op, payload, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            rusqlite::params![
                Uuid::now_v7().to_string(),
                ledger_id.to_string(),
                self.device_id,
                seq,
                hlc.to_string(),
                SCHEMA_VERSION,
                OPLOG_FORMAT_VERSION,
                entity,
                entity_id.to_string(),
                op,
                payload.to_string(),
                now_utc(),
            ],
        )?;
        Ok(())
    }

    pub fn op_count(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT count(*) FROM op_log", [], |row| row.get(0))?)
    }

    pub fn last_hlc(&self) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT hlc FROM op_log ORDER BY hlc DESC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn integrity_check(&self) -> Result<String> {
        Ok(self
            .conn
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))?)
    }

    pub fn schema_version(&self) -> Result<i64> {
        self::migrations::current_version(&self.conn)
    }

    pub fn cipher_version(&self) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("PRAGMA cipher_version", [], |row| row.get(0))
            .optional()?)
    }
}

fn key_pragma(key_hex: &str) -> String {
    format!("PRAGMA key = \"x'{key_hex}'\";")
}

/// Copy the encrypted database to `backups/pre-migrate-v{from}-to-v{to}-*.db`
/// and verify it before the caller runs schema migrations. Any failure aborts
/// the open so the live database is never migrated without a restorable copy.
fn snapshot_before_migration(
    conn: &Connection,
    path: Option<&Path>,
    key_hex: &str,
    from_version: i64,
    to_version: i64,
) -> Result<()> {
    let Some(path) = path else {
        return Ok(());
    };
    let dir = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("backups");
    fs::create_dir_all(&dir).map_err(|error| {
        StorageError::Other(format!(
            "không tạo được thư mục backup trước khi nâng cấp schema ({}): {error}",
            dir.display()
        ))
    })?;

    let stamp: String = now_utc()
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect();
    let base = format!("pre-migrate-v{from_version}-to-v{to_version}-{stamp}");
    let mut counter = 1;
    let mut target = dir.join(format!("{base}.db"));
    while target.exists() {
        target = dir.join(format!("{base}-{counter}.db"));
        counter += 1;
    }
    let temp = dir.join(format!(".{base}-{counter}-{}.tmp", Uuid::now_v7()));
    let _ = fs::remove_file(&temp);

    let attempt = (|| -> Result<()> {
        {
            let mut dest = Connection::open(&temp)?;
            dest.execute_batch(&key_pragma(key_hex))?;
            {
                let backup = rusqlite::backup::Backup::new(conn, &mut dest)?;
                backup.run_to_completion(64, Duration::from_millis(5), None)?;
            }
            // The source runs in WAL mode; make the snapshot a self-contained
            // rollback-journal file before verifying and moving it into place.
            dest.pragma_update(None, "journal_mode", "DELETE")?;
        }
        verify_snapshot(&temp, key_hex, from_version)?;
        // Windows only allows flushing a handle opened with write access.
        fs::OpenOptions::new().write(true).open(&temp)?.sync_all()?;
        fs::rename(&temp, &target)?;
        Ok(())
    })();

    if let Err(error) = attempt {
        let _ = fs::remove_file(&temp);
        return Err(StorageError::Other(format!(
            "không tạo được bản backup trước khi nâng cấp schema v{from_version} → v{to_version}; dữ liệu chưa bị thay đổi: {error}"
        )));
    }
    Ok(())
}

fn verify_snapshot(path: &Path, key_hex: &str, expected_version: i64) -> Result<()> {
    let conn = Connection::open(path)?;
    conn.execute_batch(&key_pragma(key_hex))?;
    if cfg!(feature = "sqlcipher") {
        let cipher: Option<String> = conn
            .query_row("PRAGMA cipher_version", [], |row| row.get(0))
            .optional()?;
        if cipher.as_deref().unwrap_or("").trim().is_empty() {
            return Err(StorageError::NotEncrypted);
        }
    }
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| {
        row.get::<_, i64>(0)
    })
    .map_err(map_key_error)?;
    let version = migrations::current_version(&conn)?;
    if version != expected_version {
        return Err(StorageError::Other(format!(
            "bản backup trước nâng cấp có schema v{version}, mong đợi v{expected_version}"
        )));
    }
    Ok(())
}

pub fn generate_key_hex() -> String {
    let mut bytes = [0u8; 32];
    bytes[..16].copy_from_slice(Uuid::new_v4().as_bytes());
    bytes[16..].copy_from_slice(Uuid::new_v4().as_bytes());
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn ensure_device_id(conn: &Connection) -> Result<String> {
    if let Some(existing) = meta_get(conn, DEVICE_ID_META_KEY)? {
        return Ok(existing);
    }
    let id = Uuid::now_v7().to_string();
    conn.execute(
        "INSERT INTO app_meta (key, value) VALUES (?1, ?2)",
        rusqlite::params![DEVICE_ID_META_KEY, &id],
    )?;
    Ok(id)
}

pub fn meta_get(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM app_meta WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()?)
}

pub fn meta_set(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO app_meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, value],
    )?;
    Ok(())
}

fn map_key_error(err: rusqlite::Error) -> StorageError {
    let msg = err.to_string();
    if msg.contains("not a database") || msg.contains("encrypted") {
        StorageError::BadKey
    } else {
        StorageError::Sqlite(err)
    }
}
