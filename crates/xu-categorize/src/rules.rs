//! Deterministic category rules: priority order, no ML in MVP (plan-v3 §4.2).

use serde::Deserialize;
use uuid::Uuid;

use crate::merchant::{normalize_merchant, strip_diacritics};

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Matcher {
    #[serde(default)]
    pub merchant_contains: Vec<String>,
    #[serde(default)]
    pub note_contains: Vec<String>,
    #[serde(default)]
    pub min_amount_minor: Option<i64>,
    #[serde(default)]
    pub max_amount_minor: Option<i64>,
    #[serde(default)]
    pub channel: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub id: Uuid,
    pub name: String,
    pub matcher: Matcher,
    pub category_id: Uuid,
    pub priority: i64,
    pub enabled: bool,
}

#[derive(Clone, Debug)]
pub struct RuleInput<'a> {
    pub merchant: Option<&'a str>,
    pub note: &'a str,
    pub amount_minor: i64,
    /// Magnitude used for min/max matchers.
    pub channel: Option<&'a str>,
}

impl<'a> RuleInput<'a> {
    pub fn new(note: &'a str, amount_minor: i64) -> Self {
        Self {
            merchant: None,
            note,
            amount_minor,
            channel: None,
        }
    }

    pub fn with_merchant(mut self, merchant: &'a str) -> Self {
        self.merchant = Some(merchant);
        self
    }

    pub fn with_channel(mut self, channel: &'a str) -> Self {
        self.channel = Some(channel);
        self
    }
}

/// Pick the first matching rule: lowest `priority` value wins, ties by name for
/// determinism.
pub fn matching_rule<'a>(rules: &'a [Rule], input: &RuleInput<'_>) -> Option<&'a Rule> {
    let mut ordered: Vec<&Rule> = rules.iter().filter(|r| r.enabled).collect();
    ordered.sort_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then_with(|| a.name.cmp(&b.name))
    });

    let merchant_key = input
        .merchant
        .map(normalize_merchant)
        .unwrap_or_else(|| normalize_merchant(input.note));
    let note_key = strip_diacritics(input.note).to_uppercase();
    let magnitude = input.amount_minor.abs();

    ordered.into_iter().find(|rule| {
        let matcher = &rule.matcher;
        if let Some(min) = matcher.min_amount_minor {
            if magnitude < min.abs() {
                return false;
            }
        }
        if let Some(max) = matcher.max_amount_minor {
            if magnitude > max.abs() {
                return false;
            }
        }
        if let Some(channel) = &matcher.channel {
            if input
                .channel
                .map(|c| !c.eq_ignore_ascii_case(channel))
                .unwrap_or(true)
            {
                return false;
            }
        }
        if !matcher.merchant_contains.is_empty() {
            let matches = matcher
                .merchant_contains
                .iter()
                .any(|needle| merchant_key.contains(&normalize_merchant(needle)));
            if !matches {
                return false;
            }
        }
        if !matcher.note_contains.is_empty() {
            let matches = matcher.note_contains.iter().any(|needle| {
                let needle = strip_diacritics(needle).to_uppercase();
                note_key.contains(&needle)
            });
            if !matches {
                return false;
            }
        }
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(name: &str, priority: i64, needles: &[&str], category: Uuid) -> Rule {
        Rule {
            id: Uuid::now_v7(),
            name: name.into(),
            matcher: Matcher {
                merchant_contains: needles.iter().map(|s| s.to_string()).collect(),
                ..Default::default()
            },
            category_id: category,
            priority,
            enabled: true,
        }
    }

    #[test]
    fn priority_order_is_deterministic() {
        let coffee = Uuid::from_u128(1);
        let food = Uuid::from_u128(2);
        let rules = vec![
            rule("all", 200, &[], food),
            rule("coffee", 10, &["highland", "starbucks"], coffee),
        ];
        let hit =
            matching_rule(&rules, &RuleInput::new("THANH TOAN QR HIGHLAND", -55_000)).unwrap();
        assert_eq!(hit.category_id, coffee);
    }

    #[test]
    fn disabled_rules_are_skipped() {
        let category = Uuid::from_u128(3);
        let mut r = rule("grab", 1, &["grab"], category);
        r.enabled = false;
        assert!(matching_rule(&[r], &RuleInput::new("GRAB RIDE", -45_000)).is_none());
    }

    #[test]
    fn amount_and_channel_filters() {
        let category = Uuid::from_u128(4);
        let rule = Rule {
            id: Uuid::now_v7(),
            name: "big".into(),
            matcher: Matcher {
                min_amount_minor: Some(1_000_000),
                channel: Some("bank".into()),
                ..Default::default()
            },
            category_id: category,
            priority: 1,
            enabled: true,
        };
        let mut input = RuleInput::new("x", -2_000_000).with_channel("bank");
        assert_eq!(
            matching_rule(std::slice::from_ref(&rule), &input)
                .unwrap()
                .category_id,
            category
        );
        input.channel = Some("momo");
        assert!(matching_rule(&[rule], &input).is_none());
    }
}
