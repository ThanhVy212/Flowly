-- Migration 6: category visibility, budget scope and transfer kinds.
--
-- * `categories.is_hidden` lets the user hide rarely used categories from the
--   pickers without deleting them (history and reports keep resolving names).
-- * `budgets.scope` restricts a budget to one scope. Existing rows default to
--   `all` so older budgets keep counting every expense as before; `personal`
--   and `business` count only transactions with that exact classification.
-- * `transfer_groups.kind` names the real-world movement (internal transfer,
--   credit-card payment, wallet top-up/withdraw, savings deposit/withdraw).
-- * `transfer_groups.count_in_report` is off by default so transfers keep not
--   counting as spending; when on, only the outgoing leg counts and must carry
--   an expense category (enforced by the application).
--
-- All existing rows get safe defaults; no data is rewritten.

ALTER TABLE categories ADD COLUMN is_hidden INTEGER NOT NULL DEFAULT 0
  CHECK (is_hidden IN (0, 1));

ALTER TABLE budgets ADD COLUMN scope TEXT NOT NULL DEFAULT 'all'
  CHECK (scope IN ('all', 'personal', 'business'));

ALTER TABLE transfer_groups ADD COLUMN kind TEXT NOT NULL DEFAULT 'internal'
  CHECK (kind IN ('internal', 'credit_card_payment', 'wallet_topup',
                  'wallet_withdraw', 'savings_deposit', 'savings_withdraw'));

ALTER TABLE transfer_groups ADD COLUMN count_in_report INTEGER NOT NULL DEFAULT 0
  CHECK (count_in_report IN (0, 1));
