//! Xu core domain: money, ids, HLC, transactions, balances, dedup rules.
//!
//! This crate is pure: no database, no filesystem, no network. Everything here is
//! deterministic and unit/property tested so the same rules can be reused by the
//! Windows app, the CLI and (later) the iOS FFI layer.

pub mod account;
pub mod dedup;
pub mod error;
pub mod hlc;
pub mod money;
pub mod timeutil;
pub mod transaction;
pub mod transfer;

pub use error::{Error, Result};

/// Bumped when the SQL schema changes in a breaking way.
pub const SCHEMA_VERSION: i64 = 1;

/// Bumped when the op-log encoding changes.
pub const OPLOG_FORMAT_VERSION: i64 = 1;
