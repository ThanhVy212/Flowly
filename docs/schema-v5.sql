-- Migration 5: compressed receipt images.
--
-- A scanned receipt photo is re-encoded to a small lossy WebP (max 1600 px
-- side, at most 300 KB) and kept per transaction so the user can look back at
-- the bill. Original full-size photos are never stored; the blob lives in the
-- same encrypted database and therefore travels with logical backups.

CREATE TABLE receipt_images (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  transaction_id TEXT NOT NULL REFERENCES transactions(id),
  mime TEXT NOT NULL,
  width INTEGER NOT NULL,
  height INTEGER NOT NULL,
  byte_size INTEGER NOT NULL,
  data BLOB NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE INDEX idx_receipt_images_transaction ON receipt_images(transaction_id);
