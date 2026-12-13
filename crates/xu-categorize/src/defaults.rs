//! Starter rules for Vietnamese merchants, resolved against the user's category
//! tree by name. They are a convenience, not a claim of coverage: `xu rules`
//! can show/patch them later. Deterministic and easy to disable.

use uuid::Uuid;

use crate::rules::{Matcher, Rule};

pub struct RuleSpec {
    pub name: &'static str,
    /// Lower runs first.
    pub priority: i64,
    pub merchants: &'static [&'static str],
    /// Category name inside the seeded VN tree.
    pub category: &'static str,
}

pub const DEFAULT_RULES: &[RuleSpec] = &[
    RuleSpec {
        name: "highland-coffee",
        priority: 10,
        merchants: &[
            "highland",
            "starbucks",
            "phuc long",
            "katinat",
            "coffee",
            "ca phe",
        ],
        category: "Cà phê",
    },
    RuleSpec {
        name: "ride-hailing",
        priority: 20,
        merchants: &["grab", "be group", "xanh sm", "gojek", "taxi", "mai linh"],
        category: "Grab/Taxi",
    },
    RuleSpec {
        name: "food-delivery",
        priority: 15,
        merchants: &["grabfood", "shopeefood", "baemin", "befood", "go food"],
        category: "Ăn ngoài",
    },
    RuleSpec {
        name: "groceries",
        priority: 30,
        merchants: &[
            "winmart",
            "vinmart",
            "coopmart",
            "big c",
            "go!",
            "bach hoa xanh",
            "lotteria mart",
        ],
        category: "Đi chợ",
    },
    RuleSpec {
        name: "ecommerce",
        priority: 40,
        merchants: &["shopee", "lazada", "tiki", "sendo", "tiktok shop"],
        category: "Mua sắm",
    },
    RuleSpec {
        name: "fuel",
        priority: 25,
        merchants: &[
            "petrolimex",
            "pvoil",
            "pv oil",
            "xang",
            "shell",
            "total energies",
        ],
        category: "Xăng xe",
    },
    RuleSpec {
        name: "pharmacy",
        priority: 35,
        merchants: &["long chau", "nha thuoc", "pharmacy", "benh vien", "clinic"],
        category: "Sức khỏe",
    },
    RuleSpec {
        name: "entertainment",
        priority: 50,
        merchants: &[
            "cgv",
            "lotte cinema",
            "galaxy cinema",
            "netflix",
            "spotify",
            "steam",
        ],
        category: "Giải trí",
    },
    RuleSpec {
        name: "utilities",
        priority: 45,
        merchants: &[
            "evn",
            "dien luc",
            "vnpt",
            "fpt telecom",
            "viettel",
            "cap nuoc",
        ],
        category: "Điện nước",
    },
    RuleSpec {
        name: "parking",
        priority: 55,
        merchants: &["gui xe", "parking", "vincom parking"],
        category: "Gửi xe",
    },
];

/// Builds the concrete rules, skipping any category the ledger does not have.
pub fn build_default_rules<F>(mut resolve: F) -> Vec<Rule>
where
    F: FnMut(&str) -> Option<Uuid>,
{
    let mut rules = Vec::new();
    for spec in DEFAULT_RULES {
        let Some(category_id) = resolve(spec.category) else {
            continue;
        };
        rules.push(Rule {
            id: Uuid::now_v7(),
            name: spec.name.to_string(),
            matcher: Matcher {
                merchant_contains: spec.merchants.iter().map(|m| (*m).to_string()).collect(),
                ..Default::default()
            },
            category_id,
            priority: spec.priority,
            enabled: true,
        });
    }
    rules
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{RuleInput, matching_rule};
    use std::collections::HashMap;

    #[test]
    fn resolves_and_matches_known_merchants() {
        let names = ["Cà phê", "Grab/Taxi", "Mua sắm"];
        let ids: HashMap<&str, Uuid> = names.iter().map(|name| (*name, Uuid::now_v7())).collect();
        let rules = build_default_rules(|name| ids.get(name).copied());
        assert_eq!(rules.len(), 3);

        let hit = matching_rule(
            &rules,
            &RuleInput::new("THANH TOAN QR HIGHLAND 1234", -55_000),
        )
        .unwrap();
        assert_eq!(hit.category_id, ids["Cà phê"]);

        let hit = matching_rule(&rules, &RuleInput::new("GRAB* RIDE 9988", -45_000)).unwrap();
        assert_eq!(hit.category_id, ids["Grab/Taxi"]);
    }
}
