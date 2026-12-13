//! Pure dedup rules. Storage/ingest use these; the same rules must be applied
//! again after a sync merge (plan-v3 §3.5).

use uuid::Uuid;

use crate::transaction::Source;

pub const DEFAULT_CROSS_SOURCE_WINDOW_MICROS: i64 = 10 * 60 * 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceFamily {
    Wallet,
    Bank,
    Manual,
}

pub fn source_family(source: Source) -> SourceFamily {
    match source {
        Source::Wallet => SourceFamily::Wallet,
        Source::Sms | Source::Email | Source::Api | Source::Import => SourceFamily::Bank,
        Source::Manual | Source::Ocr => SourceFamily::Manual,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub id: Uuid,
    pub account_id: Uuid,
    pub amount_minor: i64,
    /// Unix timestamp in microseconds.
    pub occurred_at_micros: i64,
    pub source: Source,
}

impl Candidate {
    pub fn new(
        id: Uuid,
        account_id: Uuid,
        amount_minor: i64,
        occurred_at_micros: i64,
        source: Source,
    ) -> Self {
        Self {
            id,
            account_id,
            amount_minor,
            occurred_at_micros,
            source,
        }
    }
}

/// Same account, same signed amount, different source family, within the window.
/// Two records from the same family are never auto-merged.
pub fn cross_source_mergeable(a: &Candidate, b: &Candidate, window_micros: i64) -> bool {
    if a.id == b.id {
        return false;
    }
    if a.account_id != b.account_id || a.amount_minor != b.amount_minor {
        return false;
    }
    if source_family(a.source) == source_family(b.source) {
        return false;
    }
    (a.occurred_at_micros - b.occurred_at_micros).abs() <= window_micros
}

/// Same family, same amount, close in time: only a "suspected duplicate" flag,
/// never a merge (`hai ly ca phe 45.000d` must stay two transactions).
pub fn same_source_suspected(a: &Candidate, b: &Candidate, window_micros: i64) -> bool {
    if a.id == b.id {
        return false;
    }
    if a.account_id != b.account_id || a.amount_minor != b.amount_minor {
        return false;
    }
    source_family(a.source) == source_family(b.source)
        && (a.occurred_at_micros - b.occurred_at_micros).abs() <= window_micros
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CrossSourceDecision {
    /// No candidate: keep as a new transaction.
    None,
    /// Exactly one candidate: merge into the survivor.
    Merge { survivor: Uuid, merged: Uuid },
    /// Several candidates: do not guess, flag all for review.
    Ambiguous { ids: Vec<Uuid> },
}

/// One-to-one merge. Deterministic survivor: bank/import wins over wallet/manual;
/// otherwise the smaller UUIDv7 wins (creation order).
pub fn decide_cross_source(
    target: &Candidate,
    candidates: &[Candidate],
    window_micros: i64,
) -> CrossSourceDecision {
    let mut matches: Vec<&Candidate> = candidates
        .iter()
        .filter(|c| cross_source_mergeable(target, c, window_micros))
        .collect();
    matches.sort_by_key(|c| (c.occurred_at_micros, c.id));

    match matches.len() {
        0 => CrossSourceDecision::None,
        1 => {
            let other = matches[0];
            let survivor = pick_survivor(target, other);
            let merged = if survivor == target.id {
                other.id
            } else {
                target.id
            };
            CrossSourceDecision::Merge { survivor, merged }
        }
        _ => CrossSourceDecision::Ambiguous {
            ids: matches.iter().map(|c| c.id).collect(),
        },
    }
}

fn pick_survivor(a: &Candidate, b: &Candidate) -> Uuid {
    let a_bank = source_family(a.source) == SourceFamily::Bank;
    let b_bank = source_family(b.source) == SourceFamily::Bank;
    match (a_bank, b_bank) {
        (true, false) => a.id,
        (false, true) => b.id,
        _ => a.id.min(b.id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60 * 1_000_000;

    fn cand(id: u128, amount: i64, minutes: i64, source: Source) -> Candidate {
        Candidate::new(
            Uuid::from_u128(id),
            Uuid::from_u128(1),
            amount,
            minutes * MIN,
            source,
        )
    }

    #[test]
    fn one_wallet_plus_one_email_merges() {
        let wallet = cand(2, -45_000, 0, Source::Wallet);
        let email = cand(1, -45_000, 2, Source::Email);
        assert!(cross_source_mergeable(
            &wallet,
            &email,
            DEFAULT_CROSS_SOURCE_WINDOW_MICROS
        ));
        let decision = decide_cross_source(
            &wallet,
            &[email.clone()],
            DEFAULT_CROSS_SOURCE_WINDOW_MICROS,
        );
        assert_eq!(
            decision,
            CrossSourceDecision::Merge {
                survivor: email.id,
                merged: wallet.id
            }
        );
    }

    #[test]
    fn two_wallet_plus_two_email_is_ambiguous() {
        let wallet = cand(10, -45_000, 0, Source::Wallet);
        let candidates = [
            cand(11, -45_000, 1, Source::Email),
            cand(12, -45_000, 2, Source::Email),
        ];
        let decision =
            decide_cross_source(&wallet, &candidates, DEFAULT_CROSS_SOURCE_WINDOW_MICROS);
        assert!(matches!(decision, CrossSourceDecision::Ambiguous { .. }));
    }

    #[test]
    fn same_family_never_merges() {
        let a = cand(20, -45_000, 0, Source::Wallet);
        let b = cand(21, -45_000, 1, Source::Wallet);
        assert!(!cross_source_mergeable(
            &a,
            &b,
            DEFAULT_CROSS_SOURCE_WINDOW_MICROS
        ));
        assert!(same_source_suspected(
            &a,
            &b,
            DEFAULT_CROSS_SOURCE_WINDOW_MICROS
        ));
        assert_eq!(
            decide_cross_source(&a, &[b], DEFAULT_CROSS_SOURCE_WINDOW_MICROS),
            CrossSourceDecision::None
        );
    }

    #[test]
    fn outside_window_does_not_merge() {
        let wallet = cand(30, -45_000, 0, Source::Wallet);
        let email = cand(31, -45_000, 11, Source::Email);
        assert!(!cross_source_mergeable(
            &wallet,
            &email,
            DEFAULT_CROSS_SOURCE_WINDOW_MICROS
        ));
    }

    #[test]
    fn different_amount_or_account_does_not_merge() {
        let wallet = cand(40, -45_000, 0, Source::Wallet);
        let mut email = cand(41, -45_000, 1, Source::Email);
        email.amount_minor = -46_000;
        assert!(!cross_source_mergeable(
            &wallet,
            &email,
            DEFAULT_CROSS_SOURCE_WINDOW_MICROS
        ));
        email.amount_minor = -45_000;
        email.account_id = Uuid::from_u128(2);
        assert!(!cross_source_mergeable(
            &wallet,
            &email,
            DEFAULT_CROSS_SOURCE_WINDOW_MICROS
        ));
    }

    #[test]
    fn survivor_is_deterministic() {
        let wallet = cand(50, -45_000, 0, Source::Wallet);
        let import = cand(49, -45_000, 0, Source::Import);
        let d = decide_cross_source(
            &wallet,
            &[import.clone()],
            DEFAULT_CROSS_SOURCE_WINDOW_MICROS,
        );
        assert_eq!(
            d,
            CrossSourceDecision::Merge {
                survivor: import.id,
                merged: wallet.id
            }
        );
    }
}
