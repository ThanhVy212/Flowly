//! Merchant normalization and deterministic category rules.

pub mod defaults;
pub mod merchant;
pub mod rules;

pub use defaults::{DEFAULT_RULES, build_default_rules};
pub use merchant::{normalize_merchant, strip_diacritics};
pub use rules::{Matcher, Rule, RuleInput, matching_rule};
