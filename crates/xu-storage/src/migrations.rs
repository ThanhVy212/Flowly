use crate::error::Result;
use rusqlite::Connection;
use xu_domain::timeutil::now_utc;

/// Ordered list of schema migrations. Version 1 is the frozen P0 schema
/// (`docs/schema.sql`); append new files, never edit an applied migration.
const MIGRATIONS: &[(i64, &str)] = &[
    (1, include_str!("../../../docs/schema.sql")),
    (2, include_str!("../../../docs/schema-v2.sql")),
    (3, include_str!("../../../docs/schema-v3.sql")),
    (4, include_str!("../../../docs/schema-v4.sql")),
    (5, include_str!("../../../docs/schema-v5.sql")),
    (6, include_str!("../../../docs/schema-v6.sql")),
];

/// Highest schema version known to this build.
pub fn latest_version() -> i64 {
    MIGRATIONS.last().map(|(version, _)| *version).unwrap_or(0)
}

pub fn apply(conn: &Connection) -> Result<()> {
    apply_until(conn, i64::MAX)
}

/// Apply pending migrations up to `max_version` (inclusive). Used by tests to
/// build a database at an older schema version for migration coverage.
pub(crate) fn apply_until(conn: &Connection, max_version: i64) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
           version INTEGER PRIMARY KEY,
           applied_at TEXT NOT NULL
         );",
    )?;

    for (version, sql) in MIGRATIONS {
        if *version > max_version {
            break;
        }
        let applied: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = ?1)",
            [version],
            |row| row.get(0),
        )?;
        if applied {
            continue;
        }

        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
            rusqlite::params![version, now_utc()],
        )?;
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
    }

    Ok(())
}

pub fn current_version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}
