//! Declarative TOML message templates (plan-v3 §4.7).
//!
//! Each pattern's regex exposes optional named groups:
//! `amount`, `balance_after`, `occurred_at` (or `time`), `reference` (or `ref`),
//! `content` (or `description`), `last4`, `channel`.

use std::path::Path;

use regex::Regex;
use serde::{Deserialize, Serialize};
use xu_domain::money::Currency;
use xu_domain::timeutil::{format_utc, parse_datetime};
use xu_domain::transaction::Channel;

use crate::amount::parse_amount_minor;
use crate::error::{IngestError, Result};

const MAX_INPUT_CHARS: usize = 64 * 1024;

#[derive(Clone, Debug, Deserialize)]
pub struct Template {
    pub id: String,
    /// `email`, `sms`, `wallet`, ...
    pub source: String,
    #[serde(default = "default_version")]
    pub version: u32,
    /// `verified` | `unverified` — kept honest about real-world coverage.
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub senders: Vec<String>,
    #[serde(default, alias = "pattern")]
    pub patterns: Vec<Pattern>,
}

fn default_version() -> u32 {
    1
}

#[derive(Clone, Debug, Deserialize)]
pub struct Pattern {
    pub name: String,
    pub regex: String,
    #[serde(default)]
    pub direction: Option<Direction>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    In,
    Out,
}

#[derive(Clone, Debug)]
pub struct ParsedTransaction {
    pub amount_minor: i64,
    pub occurred_at: String,
    pub occurred_date: String,
    pub balance_after_minor: Option<i64>,
    pub external_ref: Option<String>,
    pub note: String,
    pub account_last4: Option<String>,
    pub channel: Option<Channel>,
}

#[derive(Clone, Debug)]
pub enum ParseOutcome {
    /// Amount, direction and timestamp were all found.
    Full(ParsedTransaction),
    /// Amount and direction found; timestamp fell back to the receive time.
    Partial(ParsedTransaction),
    Failed {
        reason: String,
    },
}

#[derive(Debug)]
pub struct CompiledTemplate {
    template: Template,
    patterns: Vec<(String, Option<Direction>, String, Regex)>,
}

impl Template {
    pub fn from_toml(source: &str) -> Result<Self> {
        toml::from_str(source).map_err(|e| IngestError::Template(e.to_string()))
    }

    pub fn from_path(path: impl AsRef<Path>) -> Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Self::from_toml(&text)
    }

    pub fn compile(self) -> Result<CompiledTemplate> {
        if self.patterns.is_empty() {
            return Err(IngestError::Template(format!(
                "template {} has no patterns",
                self.id
            )));
        }
        let mut patterns = Vec::with_capacity(self.patterns.len());
        for pattern in &self.patterns {
            // `(?s)` so a template can span multiple lines of an email body.
            let regex = Regex::new(&format!("(?s){}", pattern.regex))
                .map_err(|e| IngestError::Template(format!("{}: {e}", pattern.name)))?;
            patterns.push((
                pattern.name.clone(),
                pattern.direction,
                pattern.note.clone().unwrap_or_default(),
                regex,
            ));
        }
        Ok(CompiledTemplate {
            template: self,
            patterns,
        })
    }
}

impl CompiledTemplate {
    pub fn id(&self) -> &str {
        &self.template.id
    }

    pub fn version(&self) -> u32 {
        self.template.version
    }

    pub fn source(&self) -> &str {
        &self.template.source
    }

    pub fn status(&self) -> &str {
        &self.template.status
    }

    pub fn sender_matches(&self, sender: &str) -> bool {
        if self.template.senders.is_empty() {
            return true;
        }
        let sender = sender.trim().to_ascii_lowercase();
        if sender.is_empty() {
            return false;
        }
        // Accept `Name <addr@domain>` or a bare address.
        let address = sender
            .rsplit_once('<')
            .and_then(|(_, rest)| rest.split_once('>'))
            .map(|(addr, _)| addr.trim())
            .unwrap_or(sender.as_str());
        let domain = address
            .rsplit_once('@')
            .map(|(_, domain)| domain)
            .unwrap_or("");

        self.template.senders.iter().any(|allowed| {
            let allowed = allowed.trim().to_ascii_lowercase();
            if allowed.is_empty() {
                return false;
            }
            if allowed.contains('@') {
                address == allowed
            } else {
                // Match the exact domain or a subdomain, never a substring such
                // as `evil-mbbank.com`.
                domain == allowed
                    || (!domain.is_empty() && domain.ends_with(&format!(".{allowed}")))
            }
        })
    }

    pub fn parse(&self, input: &str, received_at: &str, currency: &Currency) -> ParseOutcome {
        let input: String = input.chars().take(MAX_INPUT_CHARS).collect();

        for (name, direction, default_note, regex) in &self.patterns {
            let Some(captures) = regex.captures(&input) else {
                continue;
            };

            let Some(raw_amount) = captures.name("amount").map(|m| m.as_str()) else {
                return ParseOutcome::Failed {
                    reason: format!("pattern {name} matched but has no amount capture"),
                };
            };
            let Some(mut amount_minor) = parse_amount_minor(raw_amount, currency) else {
                return ParseOutcome::Failed {
                    reason: format!("pattern {name}: cannot parse amount {raw_amount:?}"),
                };
            };

            amount_minor = match direction {
                Some(Direction::In) => amount_minor.abs(),
                Some(Direction::Out) => -amount_minor.abs(),
                None => amount_minor,
            };

            let note = captures
                .name("content")
                .or_else(|| captures.name("description"))
                .map(|m| m.as_str().trim().to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    let whole = captures.get(0).map(|m| m.as_str().trim().to_string());
                    whole.filter(|s| !s.is_empty())
                })
                .or_else(|| Some(default_note.clone()).filter(|s| !s.is_empty()))
                .unwrap_or_default();

            let external_ref = captures
                .name("reference")
                .or_else(|| captures.name("ref"))
                .map(|m| m.as_str().trim().to_string())
                .filter(|s| !s.is_empty());

            let balance_after_minor = captures
                .name("balance_after")
                .and_then(|m| parse_amount_minor(m.as_str(), currency));

            let account_last4 = captures
                .name("last4")
                .map(|m| m.as_str().trim().to_string())
                .filter(|s| !s.is_empty());

            let channel = captures
                .name("channel")
                .and_then(|m| m.as_str().trim().to_lowercase().parse::<Channel>().ok())
                .or_else(|| detect_channel(&note));

            match captures
                .name("occurred_at")
                .or_else(|| captures.name("time"))
                .and_then(|m| parse_datetime(m.as_str()).ok())
            {
                Some(dt) => {
                    let formatted = format_utc(dt);
                    let parsed = ParsedTransaction {
                        amount_minor,
                        occurred_date: formatted[..10].to_string(),
                        occurred_at: formatted,
                        balance_after_minor,
                        external_ref,
                        note,
                        account_last4,
                        channel,
                    };
                    return ParseOutcome::Full(parsed);
                }
                None => {
                    let occurred_at = format_utc(
                        parse_datetime(received_at)
                            .unwrap_or_else(|_| time::OffsetDateTime::now_utc()),
                    );
                    return ParseOutcome::Partial(ParsedTransaction {
                        amount_minor,
                        occurred_date: occurred_at[..10].to_string(),
                        occurred_at,
                        balance_after_minor,
                        external_ref,
                        note,
                        account_last4,
                        channel,
                    });
                }
            };
        }

        ParseOutcome::Failed {
            reason: "no pattern matched".to_string(),
        }
    }
}

/// Only assign a channel when the text gives evidence (plan-v3 §4.2 step 6).
pub fn detect_channel(text: &str) -> Option<Channel> {
    let upper = text.to_ascii_uppercase();
    let has = |needle: &str| upper.contains(needle);
    if has("APPLE PAY") || has("APPLEPAY") {
        Some(Channel::ApplePay)
    } else if has("VNPAY") {
        Some(Channel::Vnpay)
    } else if has("MOMO") {
        Some(Channel::Momo)
    } else if has("QR") {
        Some(Channel::Qr)
    } else if has("POS") {
        Some(Channel::Pos)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATE: &str = r#"
id = "test-bank"
source = "email"
version = 3
status = "unverified"
senders = ["bank@example.com"]

[[pattern]]
name = "out"
direction = "out"
regex = '''So tien:\s*(?P<amount>[\d.,]+) VND.*?So du:\s*(?P<balance_after>[\d.,]+) VND.*?Luc:\s*(?P<occurred_at>\d{2}/\d{2}/\d{4} \d{2}:\d{2}).*?ND:\s*(?P<content>[^\n]+).*?Ma GD:\s*(?P<reference>[A-Z0-9]+)'''

[[pattern]]
name = "in"
direction = "in"
regex = '''NHAN\s+(?P<amount>[\d.,]+) VND.*?TK\s+(?P<last4>\d{4})'''
"#;

    fn compiled() -> CompiledTemplate {
        Template::from_toml(TEMPLATE).unwrap().compile().unwrap()
    }

    #[test]
    fn parses_full_message() {
        let text = "So tien: 45.000 VND\nSo du: 955.000 VND\nLuc: 12/12/2026 08:30\nND: GRAB* RIDE\nMa GD: FT12345";
        let outcome = compiled().parse(text, "2026-12-12T09:00:00.000000Z", &Currency::vnd());
        let ParseOutcome::Full(txn) = outcome else {
            panic!("expected full, got {outcome:?}");
        };
        assert_eq!(txn.amount_minor, -45_000);
        assert_eq!(txn.balance_after_minor, Some(955_000));
        assert_eq!(txn.occurred_date, "2026-12-12");
        assert_eq!(txn.note, "GRAB* RIDE");
        assert_eq!(txn.external_ref.as_deref(), Some("FT12345"));
        assert_eq!(txn.channel, None);
    }

    #[test]
    fn missing_time_is_partial() {
        let text = "NHAN 1.500.000 VND\nTK 1234";
        let outcome = compiled().parse(text, "2026-12-12T09:00:00.000000Z", &Currency::vnd());
        let ParseOutcome::Partial(txn) = outcome else {
            panic!("expected partial");
        };
        assert_eq!(txn.amount_minor, 1_500_000);
        assert_eq!(txn.occurred_date, "2026-12-12");
        assert_eq!(txn.account_last4.as_deref(), Some("1234"));
    }

    #[test]
    fn unmatched_is_failed() {
        let outcome = compiled().parse("hello", "2026-12-12T09:00:00.000000Z", &Currency::vnd());
        assert!(matches!(outcome, ParseOutcome::Failed { .. }));
    }

    #[test]
    fn sender_filter() {
        let c = compiled();
        assert!(c.sender_matches("Bank <bank@example.com>"));
        assert!(!c.sender_matches("other@example.com"));

        let domain = Template::from_toml(
            r#"
id = "domain"
source = "email"
senders = ["mbbank.com.vn"]

[[pattern]]
name = "p"
regex = '''(?P<amount>[0-9.]+)'''
"#,
        )
        .unwrap()
        .compile()
        .unwrap();
        assert!(domain.sender_matches("MB Bank <mb@mbbank.com.vn>"));
        assert!(domain.sender_matches("notice@mail.mbbank.com.vn"));
        assert!(!domain.sender_matches("MB <mb@evil-mbbank.com>"));
        assert!(!domain.sender_matches("mb@mbbank.com.evil.com"));
        assert!(!domain.sender_matches(""));
    }
}
