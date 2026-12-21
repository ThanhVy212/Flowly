//! Ingest pipeline (plan-v3 §4.2): raw event → parser → dedup → pending queue.

use std::path::Path;

use uuid::Uuid;
use xu_domain::dedup::{
    Candidate, CrossSourceDecision, DEFAULT_CROSS_SOURCE_WINDOW_MICROS, decide_cross_source,
    same_source_suspected, source_family,
};
use xu_domain::money::Currency;
use xu_domain::timeutil::{now_utc, parse_datetime};
use xu_domain::transaction::{DetailField, Source, Status, Transaction, TransactionDetails};

use xu_storage::{
    Db, InsertOutcome, NewRawEvent, NewTransaction, ParseState, ParseStatus, StorageError,
};

use crate::error::{IngestError, Result};
use crate::statement::{
    StatementProfile, StatementRowError, file_hash, read_statement, read_statement_file,
};
use crate::template::{CompiledTemplate, ParseOutcome};

#[derive(Clone, Debug)]
pub struct MessageIngest {
    pub raw_event_id: Option<Uuid>,
    pub parse_status: Option<ParseStatus>,
    pub transaction_id: Option<Uuid>,
    pub merged_into: Option<Uuid>,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct ImportSummary {
    pub batch_id: Uuid,
    pub inserted: usize,
    pub skipped_duplicates: usize,
    pub failed: usize,
    pub row_errors: Vec<StatementRowError>,
    pub detected_encoding: String,
}

pub struct Ingestor<'a> {
    db: &'a Db,
    window_micros: i64,
}

impl<'a> Ingestor<'a> {
    pub fn new(db: &'a Db) -> Self {
        Self {
            db,
            window_micros: DEFAULT_CROSS_SOURCE_WINDOW_MICROS,
        }
    }

    pub fn with_window_micros(mut self, window_micros: i64) -> Self {
        self.window_micros = window_micros;
        self
    }

    /// Ingest one raw message (email/SMS body) through a compiled template.
    #[allow(clippy::too_many_arguments)]
    pub fn process_message(
        &self,
        ledger_id: Uuid,
        account_id: Uuid,
        sender: Option<String>,
        external_id: Option<String>,
        payload: &str,
        received_at: Option<String>,
        template: &CompiledTemplate,
        currency: &Currency,
        auto_confirm: bool,
    ) -> Result<MessageIngest> {
        let received_at = received_at.unwrap_or_else(now_utc);
        let source = template
            .source()
            .parse::<Source>()
            .map_err(|e| IngestError::Template(format!("unknown source: {e}")))?;

        let message_details = TransactionDetails {
            kind: Some("message".into()),
            raw_text: Some(payload.to_string()),
            source: sender.clone().or_else(|| Some(template.id().to_string())),
            ..Default::default()
        };
        let raw = NewRawEvent {
            ledger_id,
            source: source.as_str().to_string(),
            sender,
            external_id,
            content_hash: content_hash(payload),
            payload: payload.to_string(),
            received_at: received_at.clone(),
            parser_id: Some(template.id().to_string()),
            import_batch_id: None,
        };
        let raw_event_id = match self.db.insert_raw_event(raw)? {
            InsertOutcome::Inserted(id) => id,
            InsertOutcome::Duplicate => {
                return Ok(MessageIngest {
                    raw_event_id: None,
                    parse_status: None,
                    transaction_id: None,
                    merged_into: None,
                    message: "raw event already ingested (idempotent skip)".into(),
                });
            }
        };

        let outcome = template.parse(payload, &received_at, currency);
        let (parsed, status) = match outcome {
            ParseOutcome::Full(parsed) => (parsed, ParseStatus::Full),
            ParseOutcome::Partial(parsed) => (parsed, ParseStatus::Partial),
            ParseOutcome::Failed { reason } => {
                self.save_parse_state(
                    raw_event_id,
                    ParseStatus::Failed,
                    template,
                    Some(reason.clone()),
                )?;
                return Ok(MessageIngest {
                    raw_event_id: Some(raw_event_id),
                    parse_status: Some(ParseStatus::Failed),
                    transaction_id: None,
                    merged_into: None,
                    message: reason,
                });
            }
        };
        self.save_parse_state(raw_event_id, status, template, None)?;

        let candidates = self.db.find_duplicate_candidates(
            account_id,
            parsed.amount_minor,
            &parsed.occurred_at,
            self.window_micros / 1_000_000,
        )?;

        let mut new_txn = NewTransaction::new(account_id, parsed.amount_minor)
            .occurred_at(parsed.occurred_at.clone())
            .occurred_date(parsed.occurred_date.clone())
            .raw_event(raw_event_id)
            .details(message_details)
            .source(source)
            .status(if auto_confirm {
                Status::Confirmed
            } else {
                Status::Pending
            });
        if !parsed.note.is_empty() {
            new_txn = new_txn.note(parsed.note.clone());
        }
        if let Some(reference) = &parsed.external_ref {
            new_txn = new_txn.external_ref(reference.clone());
        }
        if let Some(balance) = parsed.balance_after_minor {
            new_txn = new_txn.balance_after(balance);
        }
        if let Some(channel) = parsed.channel {
            new_txn = new_txn.channel(channel);
        }

        let created = match self.db.create_transaction(ledger_id, new_txn) {
            Ok(txn) => txn,
            Err(StorageError::Duplicate(message)) => {
                return Ok(MessageIngest {
                    raw_event_id: Some(raw_event_id),
                    parse_status: Some(status),
                    transaction_id: None,
                    merged_into: None,
                    message: format!("exact duplicate (same external_ref): {message}"),
                });
            }
            Err(err) => return Err(err.into()),
        };

        let mut message = "transaction created".to_string();
        let mut merged_into = None;

        let domain_candidates: Vec<Candidate> = candidates
            .iter()
            .filter_map(|txn| self.to_candidate(txn).ok().flatten())
            .collect();
        let target = self.to_candidate(&created)?.ok_or_else(|| {
            IngestError::Other("new transaction has unparsable occurred_at".into())
        })?;

        match decide_cross_source(&target, &domain_candidates, self.window_micros) {
            CrossSourceDecision::Merge { survivor, merged } => {
                self.db.merge_transactions(survivor, merged)?;
                merged_into = Some(survivor);
                message = format!("cross-source duplicate merged into {survivor}");
            }
            CrossSourceDecision::Ambiguous { ids } => {
                for id in ids {
                    self.db.flag_suspected_duplicate(created.id, id)?;
                    self.db.flag_suspected_duplicate(id, created.id)?;
                }
                message = "multiple duplicate candidates: flagged for review, not merged".into();
            }
            CrossSourceDecision::None => {
                let same_family: Vec<&Candidate> = domain_candidates
                    .iter()
                    .filter(|c| {
                        source_family(c.source) == source_family(created.source)
                            && same_source_suspected(c, &target, self.window_micros)
                    })
                    .collect();
                if let Some(first) = same_family.first() {
                    self.db.flag_suspected_duplicate(created.id, first.id)?;
                    message = "same-source lookalike: flagged suspected duplicate".into();
                }
            }
        }

        Ok(MessageIngest {
            raw_event_id: Some(raw_event_id),
            parse_status: Some(status),
            transaction_id: Some(created.id),
            merged_into,
            message,
        })
    }

    pub fn import_statement_file(
        &self,
        ledger_id: Uuid,
        account_id: Uuid,
        path: impl AsRef<Path>,
        profile: &StatementProfile,
        currency: &Currency,
        auto_confirm: bool,
    ) -> Result<ImportSummary> {
        let path_ref = path.as_ref();
        let bytes = std::fs::read(path_ref)?;
        let file_name = path_ref
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_string);
        self.import_statement_bytes(
            ledger_id,
            account_id,
            bytes.as_slice(),
            file_name,
            profile,
            currency,
            auto_confirm,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn import_statement_bytes(
        &self,
        ledger_id: Uuid,
        account_id: Uuid,
        bytes: &[u8],
        file_name: Option<String>,
        profile: &StatementProfile,
        currency: &Currency,
        auto_confirm: bool,
    ) -> Result<ImportSummary> {
        let read = read_statement(bytes, profile, currency, account_id)?;
        let mut row_errors = read.errors;
        let statement_source = file_name
            .clone()
            .unwrap_or_else(|| format!("sao kê {}", profile.bank.trim()));

        let batch_id = self.db.create_import_batch(
            ledger_id,
            xu_storage::NewImportBatch {
                account_id,
                source: "import".into(),
                file_name,
                file_hash: file_hash(bytes),
                profile_id: None,
            },
        )?;

        let mut inserted = 0;
        let mut skipped = 0;
        let mut failed = 0;

        for row in &read.rows {
            if self
                .db
                .import_fingerprint_exists(account_id, &row.fingerprint)?
            {
                skipped += 1;
                continue;
            }
            let row_details = TransactionDetails {
                kind: Some("statement".into()),
                fields: row
                    .fields
                    .iter()
                    .map(|(label, value)| DetailField {
                        label: label.clone(),
                        value: value.clone(),
                    })
                    .collect(),
                raw_text: Some(
                    row.fields
                        .iter()
                        .map(|(label, value)| format!("{label}: {value}"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                ),
                source: Some(statement_source.clone()),
                ..Default::default()
            };
            let mut new_txn = NewTransaction::new(account_id, row.amount_minor)
                .occurred_at(row.occurred_at.clone())
                .occurred_date(row.occurred_date.clone())
                .source(Source::Import)
                .status(if auto_confirm {
                    Status::Confirmed
                } else {
                    Status::Pending
                })
                .details(row_details)
                .import_batch(batch_id)
                .import_fingerprint(row.fingerprint.clone())
                .channel(
                    crate::template::detect_channel(&row.description)
                        .unwrap_or(xu_domain::transaction::Channel::Bank),
                );
            if !row.description.is_empty() {
                new_txn = new_txn.note(row.description.clone());
            }
            if let Some(reference) = &row.reference {
                new_txn = new_txn.external_ref(reference.clone());
            }
            if let Some(balance) = row.balance_after_minor {
                new_txn = new_txn.balance_after(balance);
            }

            match self.db.create_transaction(ledger_id, new_txn) {
                Ok(_) => inserted += 1,
                Err(StorageError::Duplicate(_)) => skipped += 1,
                Err(err) => {
                    failed += 1;
                    row_errors.push(StatementRowError {
                        line: row.line,
                        message: err.to_string(),
                    });
                }
            }
        }

        let status = if failed > 0 && inserted == 0 {
            "failed"
        } else {
            "committed"
        };
        let error = (failed > 0).then(|| format!("{failed} rows failed"));
        self.db
            .finish_import_batch(batch_id, status, inserted as i64, error.as_deref())?;

        Ok(ImportSummary {
            batch_id,
            inserted,
            skipped_duplicates: skipped,
            failed,
            row_errors,
            detected_encoding: read.detected_encoding.to_string(),
        })
    }

    fn save_parse_state(
        &self,
        raw_event_id: Uuid,
        status: ParseStatus,
        template: &CompiledTemplate,
        error: Option<String>,
    ) -> Result<()> {
        self.db.set_parse_state(&ParseState {
            raw_event_id,
            parse_status: status,
            parser_id: Some(template.id().to_string()),
            parser_version: Some(template.version().to_string()),
            error,
            parsed_at: Some(now_utc()),
        })?;
        Ok(())
    }

    fn to_candidate(&self, txn: &Transaction) -> Result<Option<Candidate>> {
        let Ok(dt) = parse_datetime(&txn.occurred_at) else {
            return Ok(None);
        };
        Ok(Some(Candidate::new(
            txn.id,
            txn.account_id,
            txn.amount_minor,
            dt.unix_timestamp_nanos() as i64 / 1_000,
            txn.source,
        )))
    }
}

pub fn content_hash(payload: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(payload.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Convenience re-export used by the CLI and tests.
pub fn read_statement_file_for_test(
    path: impl AsRef<Path>,
    profile: &StatementProfile,
    currency: &Currency,
    account_id: Uuid,
) -> Result<crate::statement::StatementRead> {
    Ok(read_statement_file(path, profile, currency, account_id)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xu_domain::account::AccountType;
    use xu_storage::{NewAccount, generate_key_hex};

    fn setup() -> (Db, Uuid, Uuid) {
        let db = Db::open_in_memory(&generate_key_hex()).unwrap();
        let ledger = db.default_ledger().unwrap().unwrap();
        let account = db
            .create_account(ledger.id, NewAccount::new("MB", AccountType::Bank, "VND"))
            .unwrap();
        (db, ledger.id, account.id)
    }

    fn template() -> CompiledTemplate {
        crate::template::Template::from_toml(
            r#"
id = "test-bank"
source = "email"
version = 1
[[pattern]]
name = "out"
direction = "out"
regex = '''So tien:\s*(?P<amount>[\d.,]+) VND.*?Luc:\s*(?P<occurred_at>\d{2}/\d{2}/\d{4} \d{2}:\d{2}).*?ND:\s*(?P<content>[^\n]+)'''
"#,
        )
        .unwrap()
        .compile()
        .unwrap()
    }

    #[test]
    fn full_message_creates_pending_transaction() {
        let (db, ledger, account) = setup();
        let ingestor = Ingestor::new(&db);
        let outcome = ingestor
            .process_message(
                ledger,
                account,
                Some("bank@example.com".into()),
                Some("msg-1".into()),
                "So tien: 45.000 VND\nLuc: 12/12/2026 08:30\nND: GRAB* RIDE",
                None,
                &template(),
                &Currency::vnd(),
                false,
            )
            .unwrap();
        assert!(outcome.transaction_id.is_some());
        assert_eq!(outcome.parse_status, Some(ParseStatus::Full));
        let txn = db
            .get_transaction(outcome.transaction_id.unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(txn.status, Status::Pending);
        assert_eq!(txn.amount_minor, -45_000);
        assert_eq!(txn.source, Source::Email);
        let details = txn.details().expect("message details");
        assert_eq!(details.kind.as_deref(), Some("message"));
        assert!(details
            .raw_text
            .as_deref()
            .is_some_and(|raw| raw.contains("GRAB* RIDE")));
    }

    #[test]
    fn exact_same_email_twice_is_idempotent() {
        let (db, ledger, account) = setup();
        let ingestor = Ingestor::new(&db);
        let payload = "So tien: 45.000 VND\nLuc: 12/12/2026 08:30\nND: CAFE";
        let first = ingestor
            .process_message(
                ledger,
                account,
                None,
                Some("msg-2".into()),
                payload,
                None,
                &template(),
                &Currency::vnd(),
                false,
            )
            .unwrap();
        assert!(first.transaction_id.is_some());
        let second = ingestor
            .process_message(
                ledger,
                account,
                None,
                Some("msg-2".into()),
                payload,
                None,
                &template(),
                &Currency::vnd(),
                false,
            )
            .unwrap();
        assert!(second.transaction_id.is_none());
        assert_eq!(
            db.query_transactions(ledger, &Default::default())
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn statement_import_is_idempotent_and_undoable() {
        let (db, ledger, account) = setup();
        let ingestor = Ingestor::new(&db);
        let profile = StatementProfile {
            bank: "ACB".into(),
            delimiter: None,
            skip_rows: 0,
            amount_convention: crate::statement::AmountConvention::Signed,
            columns: crate::statement::ColumnMap {
                date: "date".into(),
                description: Some("desc".into()),
                amount: Some("amount".into()),
                debit: None,
                credit: None,
                balance: Some("balance".into()),
                reference: Some("ref".into()),
            },
        };
        let csv = "date,desc,amount,balance,ref\n\
                   12/12/2026,GRAB,-45000,955000,FT1\n\
                   11/12/2026,LUONG,10000000,1000000,FT2\n";
        let first = ingestor
            .import_statement_bytes(
                ledger,
                account,
                csv.as_bytes(),
                Some("acb.csv".into()),
                &profile,
                &Currency::vnd(),
                true,
            )
            .unwrap();
        assert_eq!(first.inserted, 2);
        assert_eq!(first.failed, 0);
        let imported = db.query_transactions(ledger, &Default::default()).unwrap();
        let grab = imported
            .iter()
            .find(|txn| txn.note.as_deref() == Some("GRAB"))
            .expect("GRAB row");
        let details = grab.details().expect("statement details");
        assert_eq!(details.kind.as_deref(), Some("statement"));
        assert_eq!(details.source.as_deref(), Some("acb.csv"));
        let labels: Vec<&str> = details
            .fields
            .iter()
            .map(|field| field.label.as_str())
            .collect();
        assert!(labels.contains(&"date"), "{labels:?}");
        assert!(labels.contains(&"desc"), "{labels:?}");
        assert!(labels.contains(&"amount"), "{labels:?}");
        assert!(labels.contains(&"balance"), "{labels:?}");
        assert!(labels.contains(&"ref"), "{labels:?}");
        assert!(details
            .raw_text
            .as_deref()
            .is_some_and(|raw| raw.contains("GRAB") && raw.contains("FT1")));

        let second = ingestor
            .import_statement_bytes(
                ledger,
                account,
                csv.as_bytes(),
                Some("acb.csv".into()),
                &profile,
                &Currency::vnd(),
                true,
            )
            .unwrap();
        assert_eq!(second.inserted, 0);
        assert_eq!(second.skipped_duplicates, 2);
        assert_eq!(db.account_balance(account).unwrap(), 9_955_000);

        db.undo_import_batch(first.batch_id).unwrap();
        assert_eq!(db.account_balance(account).unwrap(), 0);
    }
}
