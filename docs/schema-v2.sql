-- Migration 2: personal vs business spending.
--
-- A transaction with `scope = 'business'` is company spending (equipment,
-- employee advances, travel, ...) that the user forwards to an accountant.
-- `scope IS NULL` means "not classified yet"; personal reports show NULL rows as
-- "chưa phân loại" so they are never silently hidden.
--
-- `amount_minor` is the gross amount paid; `vat_minor` is the VAT *included* in
-- it, so the accountant report exports goods value = gross - VAT.

ALTER TABLE categories ADD COLUMN scope TEXT
  CHECK (scope IN ('personal','business'));
ALTER TABLE transactions ADD COLUMN scope TEXT
  CHECK (scope IN ('personal','business'));
ALTER TABLE transactions ADD COLUMN business_party TEXT;
ALTER TABLE transactions ADD COLUMN invoice_number TEXT;
ALTER TABLE transactions ADD COLUMN vat_minor INTEGER;
ALTER TABLE transactions ADD COLUMN reimbursable INTEGER NOT NULL DEFAULT 0;
ALTER TABLE transactions ADD COLUMN reported_at TEXT;

CREATE INDEX ix_categories_scope ON categories(ledger_id, scope, sort_order);
CREATE INDEX ix_transactions_scope_date ON transactions(ledger_id, scope, occurred_date);
CREATE INDEX ix_transactions_business_report
  ON transactions(ledger_id, scope, reported_at, occurred_date);
