//! Logical table dump/restore.
//!
//! `TABLES` is the fixed allowlist and also the insertion order (parents before
//! children). Restore uses `PRAGMA defer_foreign_keys = ON` so self-referencing
//! rows (`transactions.merged_into_id`) can arrive in any order.

use rusqlite::Connection;
use rusqlite::types::ValueRef;
use serde_json::{Map, Value};

use crate::error::{BackupError, Result};

use crate::format::to_hex;

/// Parent-before-child order. `op_log` last because it references nothing.
pub const TABLES: &[&str] = &[
    "app_meta",
    "ledgers",
    "accounts",
    "categories",
    "tags",
    "merchants",
    "merchant_aliases",
    "contacts",
    "payment_instruments",
    "import_profiles",
    "import_batches",
    "raw_events",
    "raw_event_parse_state",
    "account_source_profiles",
    "balance_checkpoints",
    "rules",
    "budgets",
    "recurring",
    "goals",
    "debts",
    "transfer_groups",
    "transactions",
    "transaction_tags",
    "debt_payments",
    "attachments",
    "receipt_images",
    "fx_rates",
    "op_log",
];

#[derive(Clone, Debug)]
pub struct TableDump {
    pub name: &'static str,
    /// One JSON object per row (`Value::Object`), already serialized.
    pub rows: Vec<String>,
}

/// Dumps every allowlisted table. The JSONL line format built by the caller is
/// `{"t":"<table>","r":{...}}` and per-table checksums cover whole lines, so a
/// verifier can hash raw bytes without re-serializing.
pub fn dump_tables(conn: &Connection) -> Result<Vec<TableDump>> {
    let mut dumps = Vec::with_capacity(TABLES.len());
    for table in TABLES {
        let mut stmt = conn.prepare(&format!("SELECT * FROM \"{table}\""))?;
        let columns: Vec<String> = stmt
            .column_names()
            .into_iter()
            .map(str::to_string)
            .collect();
        let mut rows = Vec::new();

        let mut query = stmt.query([])?;
        while let Some(row) = query.next()? {
            let mut object = Map::with_capacity(columns.len());
            for (index, column) in columns.iter().enumerate() {
                object.insert(column.clone(), value_to_json(row.get_ref(index)?));
            }
            rows.push(serde_json::to_string(&Value::Object(object))?);
        }

        dumps.push(TableDump { name: table, rows });
    }
    Ok(dumps)
}

fn value_to_json(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => Value::from(i),
        ValueRef::Real(f) => Value::from(f),
        ValueRef::Text(bytes) => Value::from(String::from_utf8_lossy(bytes).to_string()),
        ValueRef::Blob(bytes) => {
            let mut object = Map::with_capacity(1);
            object.insert("$blob".into(), Value::from(to_hex(bytes)));
            Value::Object(object)
        }
    }
}

/// Deletes every allowlisted row (except the local `device_id` meta key).
pub fn clear_tables(conn: &Connection) -> Result<()> {
    for table in TABLES.iter().rev() {
        if *table == "app_meta" {
            // Handled below: the target machine's device id must survive.
            continue;
        }
        conn.execute(&format!("DELETE FROM \"{table}\""), [])?;
    }
    conn.execute("DELETE FROM app_meta WHERE key <> 'device_id'", [])?;
    Ok(())
}

pub fn insert_row(conn: &Connection, table: &str, row: &Value) -> Result<()> {
    if !TABLES.contains(&table) {
        return Err(BackupError::Corrupted(format!("unknown table {table:?}")));
    }
    let object = row
        .as_object()
        .ok_or_else(|| BackupError::Corrupted(format!("row in {table} is not an object")))?;
    if object.is_empty() {
        return Ok(());
    }

    // Never overwrite the new machine's identity while restoring.
    if table == "app_meta"
        && object
            .get("key")
            .and_then(Value::as_str)
            .is_some_and(|key| key == "device_id")
    {
        return Ok(());
    }

    let columns: Vec<String> = object.keys().map(|k| quote_ident(k)).collect();
    let placeholders: Vec<String> = (1..=object.len()).map(|i| format!("?{i}")).collect();
    let sql = format!(
        "INSERT INTO \"{}\" ({}) VALUES ({})",
        table,
        columns.join(", "),
        placeholders.join(", ")
    );
    let values: Vec<rusqlite::types::Value> = object
        .values()
        .map(json_to_sql)
        .collect::<Result<Vec<_>>>()?;
    conn.execute(&sql, rusqlite::params_from_iter(values))?;
    Ok(())
}

fn json_to_sql(value: &Value) -> Result<rusqlite::types::Value> {
    use rusqlite::types::Value as Sql;
    Ok(match value {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(i64::from(*b)),
        Value::Number(number) => match number.as_i64() {
            Some(i) => Sql::Integer(i),
            None => Sql::Real(
                number
                    .as_f64()
                    .ok_or_else(|| BackupError::Corrupted("bad number".into()))?,
            ),
        },
        Value::String(text) => Sql::Text(text.clone()),
        Value::Array(_) => {
            return Err(BackupError::Corrupted("unexpected array value".into()));
        }
        Value::Object(object) => match object.get("$blob").and_then(Value::as_str) {
            Some(hex) => Sql::Blob(
                crate::format::from_hex(hex)
                    .ok_or_else(|| BackupError::Corrupted("bad blob hex".into()))?,
            ),
            None => {
                return Err(BackupError::Corrupted("unexpected object value".into()));
            }
        },
    })
}

fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}
