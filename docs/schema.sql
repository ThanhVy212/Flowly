-- Xu — schema P0 (frozen for Phase 0/1)
--
-- Nguồn: plan-v3.md §3.2, §3.3.
-- Khác biệt so với plan (có chủ đích, đã ghi trong decision log):
--   * transactions.import_fingerprint + unique index: dedup theo fingerprint của import (§3.6).
--   * op_log.seq là số thứ tự tăng dần theo từng device (unique device_id, seq).
--
-- Mọi bảng nghiệp vụ có created_at, updated_at (HLC), device_id, deleted_at (HLC).
-- Bảng bất biến: op_log, fx_rates; raw_events có parse state ở bảng riêng.

CREATE TABLE app_meta (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS schema_migrations (
  version INTEGER PRIMARY KEY,
  applied_at TEXT NOT NULL
);

CREATE TABLE ledgers (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  base_currency TEXT NOT NULL,
  kind TEXT NOT NULL DEFAULT 'personal',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE accounts (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  name TEXT NOT NULL,
  type TEXT NOT NULL CHECK (type IN ('cash','bank','ewallet','credit_card','savings')),
  currency TEXT NOT NULL,
  opening_balance_minor INTEGER NOT NULL DEFAULT 0,
  opening_date TEXT NOT NULL,
  institution TEXT,
  last4 TEXT,
  is_archived INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE categories (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  parent_id TEXT REFERENCES categories(id),
  name TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('income','expense')),
  sort_order INTEGER NOT NULL DEFAULT 0,
  icon TEXT,
  color TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE tags (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  name TEXT NOT NULL,
  color TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE merchants (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  name TEXT NOT NULL,
  normalized_name TEXT NOT NULL,
  default_category_id TEXT REFERENCES categories(id),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE merchant_aliases (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  merchant_id TEXT NOT NULL REFERENCES merchants(id),
  alias TEXT NOT NULL,
  normalized_alias TEXT NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE contacts (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  name TEXT NOT NULL,
  note TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE payment_instruments (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  account_id TEXT NOT NULL REFERENCES accounts(id),
  kind TEXT NOT NULL CHECK (kind IN ('apple_pay','vnpay','momo','card','bank_app','other')),
  label TEXT NOT NULL,
  institution TEXT,
  last4 TEXT,
  network TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE import_profiles (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  bank TEXT NOT NULL,
  format TEXT NOT NULL,
  column_map_json TEXT NOT NULL,
  date_format TEXT,
  amount_convention TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE import_batches (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  account_id TEXT REFERENCES accounts(id),
  source TEXT NOT NULL,
  file_name TEXT,
  file_hash TEXT NOT NULL,
  profile_id TEXT REFERENCES import_profiles(id),
  imported_at TEXT NOT NULL,
  row_count INTEGER NOT NULL DEFAULT 0,
  status TEXT NOT NULL CHECK (status IN ('preview','committed','failed','undone')),
  error TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE raw_events (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  source TEXT NOT NULL,
  sender TEXT,
  external_id TEXT,
  content_hash TEXT NOT NULL,
  payload TEXT NOT NULL,
  received_at TEXT NOT NULL,
  parser_id TEXT,
  import_batch_id TEXT REFERENCES import_batches(id),
  created_at TEXT NOT NULL,
  device_id TEXT NOT NULL
);

CREATE TABLE raw_event_parse_state (
  raw_event_id TEXT PRIMARY KEY REFERENCES raw_events(id),
  parse_status TEXT NOT NULL CHECK (parse_status IN ('full','partial','failed','skipped')),
  parser_id TEXT,
  parser_version TEXT,
  error TEXT,
  parsed_at TEXT,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL
);

CREATE TABLE account_source_profiles (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  account_id TEXT NOT NULL REFERENCES accounts(id),
  source TEXT NOT NULL,
  mode TEXT NOT NULL CHECK (mode IN ('realtime','batch','manual','none')),
  sender TEXT,
  coverage TEXT NOT NULL DEFAULT 'unknown' CHECK (coverage IN ('full','partial','unknown')),
  last_sync_at TEXT,
  config_json TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE balance_checkpoints (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  account_id TEXT NOT NULL REFERENCES accounts(id),
  as_of TEXT NOT NULL,
  balance_minor INTEGER NOT NULL,
  currency TEXT NOT NULL,
  source TEXT NOT NULL,
  statement_import_id TEXT REFERENCES import_batches(id),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE rules (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  name TEXT NOT NULL,
  matcher_json TEXT NOT NULL,
  category_id TEXT NOT NULL REFERENCES categories(id),
  priority INTEGER NOT NULL DEFAULT 100,
  enabled INTEGER NOT NULL DEFAULT 1,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE budgets (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  category_id TEXT REFERENCES categories(id),
  period TEXT NOT NULL CHECK (period IN ('weekly','monthly','yearly')),
  start_date TEXT NOT NULL,
  limit_minor INTEGER NOT NULL,
  currency TEXT NOT NULL,
  rollover INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE recurring (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  name TEXT NOT NULL,
  account_id TEXT NOT NULL REFERENCES accounts(id),
  category_id TEXT REFERENCES categories(id),
  amount_minor INTEGER NOT NULL,
  currency TEXT NOT NULL,
  rrule TEXT NOT NULL,
  next_due TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','paused','ended')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE goals (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  name TEXT NOT NULL,
  target_minor INTEGER NOT NULL,
  currency TEXT NOT NULL,
  deadline TEXT,
  account_id TEXT REFERENCES accounts(id),
  status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','done','paused')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE debts (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  contact_id TEXT REFERENCES contacts(id),
  direction TEXT NOT NULL CHECK (direction IN ('lend','borrow')),
  principal_minor INTEGER NOT NULL,
  currency TEXT NOT NULL,
  due_date TEXT,
  status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','partial','settled','written_off')),
  note TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE transfer_groups (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  from_transaction_id TEXT,
  to_transaction_id TEXT,
  rate_num INTEGER,
  rate_den INTEGER,
  status TEXT NOT NULL DEFAULT 'proposed' CHECK (status IN ('proposed','confirmed','broken')),
  confidence REAL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE transactions (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  account_id TEXT NOT NULL REFERENCES accounts(id),
  amount_minor INTEGER NOT NULL,
  currency TEXT NOT NULL,
  occurred_at TEXT NOT NULL,
  occurred_date TEXT NOT NULL,
  category_id TEXT REFERENCES categories(id),
  merchant_id TEXT REFERENCES merchants(id),
  note TEXT,
  status TEXT NOT NULL CHECK (status IN ('pending','confirmed')),
  source TEXT NOT NULL CHECK (source IN ('manual','sms','email','wallet','api','import','ocr')),
  sources_json TEXT NOT NULL DEFAULT '[]',
  channel TEXT CHECK (channel IN ('bank','momo','vnpay','apple_pay','qr','pos','cash','card','other')),
  external_ref TEXT,
  balance_after_minor INTEGER,
  transfer_group_id TEXT REFERENCES transfer_groups(id),
  suspected_duplicate_of TEXT REFERENCES transactions(id),
  merged_into_id TEXT REFERENCES transactions(id),
  raw_event_id TEXT REFERENCES raw_events(id),
  import_batch_id TEXT REFERENCES import_batches(id),
  import_fingerprint TEXT,
  payment_instrument_id TEXT REFERENCES payment_instruments(id),
  goal_id TEXT REFERENCES goals(id),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE transaction_tags (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  transaction_id TEXT NOT NULL REFERENCES transactions(id),
  tag_id TEXT NOT NULL REFERENCES tags(id),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE debt_payments (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  debt_id TEXT NOT NULL REFERENCES debts(id),
  transaction_id TEXT REFERENCES transactions(id),
  amount_minor INTEGER NOT NULL,
  currency TEXT NOT NULL,
  paid_at TEXT NOT NULL,
  note TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE attachments (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL REFERENCES ledgers(id),
  transaction_id TEXT NOT NULL REFERENCES transactions(id),
  blob_ref TEXT NOT NULL,
  kind TEXT NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  device_id TEXT NOT NULL,
  deleted_at TEXT
);

CREATE TABLE fx_rates (
  date TEXT NOT NULL,
  base TEXT NOT NULL,
  quote TEXT NOT NULL,
  rate_num INTEGER NOT NULL,
  rate_den INTEGER NOT NULL,
  source TEXT NOT NULL,
  fetched_at TEXT NOT NULL,
  PRIMARY KEY (date, base, quote, source)
);

CREATE TABLE op_log (
  id TEXT PRIMARY KEY,
  ledger_id TEXT NOT NULL,
  device_id TEXT NOT NULL,
  seq INTEGER NOT NULL,
  hlc TEXT NOT NULL,
  schema_version INTEGER NOT NULL,
  oplog_format_version INTEGER NOT NULL,
  entity TEXT NOT NULL,
  entity_id TEXT NOT NULL,
  op TEXT NOT NULL CHECK (op IN (
    'create','patch','delete','restore','merge','unmerge',
    'transfer_link','transfer_unlink'
  )),
  payload TEXT NOT NULL,
  created_at TEXT NOT NULL
);

CREATE UNIQUE INDEX ux_op_log_device_seq ON op_log(device_id, seq);
CREATE INDEX ix_op_log_ledger_hlc ON op_log(ledger_id, hlc);
CREATE INDEX ix_op_log_entity ON op_log(entity, entity_id, hlc);

CREATE UNIQUE INDEX ux_transactions_external
  ON transactions(account_id, external_ref)
  WHERE external_ref IS NOT NULL AND deleted_at IS NULL;

CREATE UNIQUE INDEX ux_transactions_import_fingerprint
  ON transactions(account_id, import_fingerprint)
  WHERE import_fingerprint IS NOT NULL AND deleted_at IS NULL;

CREATE INDEX ix_transactions_ledger_date ON transactions(ledger_id, occurred_date, occurred_at);
CREATE INDEX ix_transactions_account_date ON transactions(account_id, occurred_date, occurred_at);
CREATE INDEX ix_transactions_category_date ON transactions(category_id, occurred_date);
CREATE INDEX ix_transactions_status ON transactions(status);
CREATE INDEX ix_transactions_transfer ON transactions(transfer_group_id);
CREATE INDEX ix_transactions_dup ON transactions(suspected_duplicate_of);
CREATE INDEX ix_transactions_import ON transactions(import_batch_id);
CREATE INDEX ix_transactions_merchant ON transactions(merchant_id, occurred_date);
CREATE INDEX ix_transactions_goal ON transactions(goal_id);
CREATE INDEX ix_transactions_raw_event ON transactions(raw_event_id);

CREATE UNIQUE INDEX ux_raw_events_external ON raw_events(source, external_id)
  WHERE external_id IS NOT NULL;
CREATE UNIQUE INDEX ux_raw_events_hash ON raw_events(source, content_hash)
  WHERE external_id IS NULL;

CREATE UNIQUE INDEX ux_tags_ledger_name ON tags(ledger_id, name) WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX ux_transaction_tags ON transaction_tags(transaction_id, tag_id) WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX ux_account_source ON account_source_profiles(account_id, source) WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX ux_balance_checkpoints ON balance_checkpoints(account_id, as_of, source) WHERE deleted_at IS NULL;
CREATE INDEX ix_import_batches_hash ON import_batches(account_id, file_hash);
CREATE INDEX ix_merchants_normalized ON merchants(ledger_id, normalized_name);
CREATE INDEX ix_category_parent ON categories(ledger_id, parent_id);
CREATE INDEX ix_budgets_category ON budgets(ledger_id, category_id, start_date);
CREATE INDEX ix_recurring_due ON recurring(ledger_id, next_due);
CREATE INDEX ix_debts_due ON debts(ledger_id, due_date);
