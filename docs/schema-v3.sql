-- Migration 3: multi-currency with VND base amount.
--
-- `amount_minor` stays in the transaction's original `currency` (what the
-- receipt / card statement shows). `base_amount_minor` is the signed VND value
-- used by every report, total and account balance of a VND account.
-- `fx_rate_num / fx_rate_den` snapshot the rate (1 foreign unit = num/den VND)
-- on the transaction date so history never changes when rates do.
--
-- VND rows have base_amount_minor = amount_minor and NULL rate fields.
-- Existing rows are backfilled so old behaviour is preserved.

ALTER TABLE transactions ADD COLUMN base_amount_minor INTEGER;
ALTER TABLE transactions ADD COLUMN fx_rate_num INTEGER;
ALTER TABLE transactions ADD COLUMN fx_rate_den INTEGER;

UPDATE transactions SET base_amount_minor = amount_minor WHERE base_amount_minor IS NULL;

CREATE INDEX ix_transactions_base_date ON transactions(ledger_id, occurred_date);
