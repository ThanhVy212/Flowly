-- Migration 4: transaction details log.
--
-- Receipts, bank notifications and statement rows keep their content, not just
-- the total: `details_json` stores a JSON object with the parsed line items
-- (`items`), labelled fields (`fields`) and original text (`rawText`).
-- Keeping it on the transaction makes the detail survive undo/merge, backup
-- and every screen that lists transactions (pending, recent, reports).

ALTER TABLE transactions ADD COLUMN details_json TEXT;
