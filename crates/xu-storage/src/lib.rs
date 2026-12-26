//! SQLCipher storage, migrations, repositories and the sync-ready write path.
//!
//! `xu-storage` has no default features. Enable `sqlcipher` from the binary
//! crate (or `cargo test --features sqlcipher`) for real builds. The `plain`
//! feature exists only so CI/dev machines without the SQLCipher/OpenSSL
//! toolchain can compile; never ship it.

mod db;
pub mod error;
mod migrations;
mod repo;
mod seed;

pub use db::{Db, KEY_HEX_LEN, generate_key_hex, meta_get, meta_set};
pub use error::{Result, StorageError};
pub use repo::{
    Category, ImportBatch, InsertOutcome, Ledger, NewAccount, NewCheckpoint, NewImportBatch,
    NewImportProfile, NewRawEvent, NewSourceProfile, NewTransaction, ParseState, ParseStatus,
    ReceiptImage, ReceiptImageInfo, SourceProfile, TxnQuery,
};

pub use xu_domain::account::{Account, AccountType};
pub use xu_domain::transaction::{Channel, ExpenseScope, Source, Status, Transaction};

#[cfg(test)]
mod tests {
    use super::*;
    use xu_domain::money::Currency;
    use xu_domain::transfer::validate_pair;

    fn db() -> Db {
        Db::open_in_memory(&generate_key_hex()).expect("open")
    }

    fn ledger(db: &Db) -> uuid::Uuid {
        db.default_ledger().unwrap().expect("default ledger").id
    }

    #[test]
    fn fresh_db_has_schema_and_seed() {
        let db = db();
        assert_eq!(db.device_id().len(), 36);
        let ledger = ledger(&db);
        let categories = db.list_categories(ledger).unwrap();
        assert!(categories.iter().any(|c| c.name == "Ăn uống"));
        assert!(categories.iter().any(|c| c.parent_id.is_some()));
        assert!(db.list_accounts(ledger, false).unwrap().is_empty());
        assert!(db.op_count().unwrap() > 0);
        assert_eq!(db.integrity_check().unwrap(), "ok");
    }

    #[test]
    fn pending_does_not_count_toward_balance() {
        let db = db();
        let ledger = ledger(&db);
        let account = db
            .create_account(
                ledger,
                NewAccount {
                    name: "MB".into(),
                    account_type: AccountType::Bank,
                    currency: "VND".into(),
                    opening_balance_minor: 1_000_000,
                    opening_date: "2026-12-01".into(),
                    institution: Some("MB".into()),
                    last4: Some("1234".into()),
                },
            )
            .unwrap();

        let t1 = db
            .create_transaction(
                ledger,
                NewTransaction::new(account.id, -45_000)
                    .occurred_date("2026-12-12")
                    .occurred_at("2026-12-12T08:00:00.000000Z"),
            )
            .unwrap();
        assert_eq!(db.account_balance(account.id).unwrap(), 1_000_000);

        db.confirm_transactions(&[t1.id]).unwrap();
        assert_eq!(db.account_balance(account.id).unwrap(), 955_000);

        db.soft_delete_transaction(t1.id).unwrap();
        assert_eq!(db.account_balance(account.id).unwrap(), 1_000_000);
    }

    #[test]
    fn setting_category_is_idempotent_and_logged() {
        let db = db();
        let ledger = ledger(&db);
        let account = db
            .create_account(ledger, NewAccount::new("MB", AccountType::Bank, "VND"))
            .unwrap();
        let txn = db
            .create_transaction(ledger, NewTransaction::new(account.id, -20_000))
            .unwrap();
        let category = db.find_category(ledger, "Grab/Taxi").unwrap().unwrap();
        let before = db.op_count().unwrap();

        db.set_transaction_category(txn.id, category.id).unwrap();
        let stored = db.get_transaction(txn.id).unwrap().unwrap();
        assert_eq!(stored.category_id, Some(category.id));
        assert_eq!(db.op_count().unwrap(), before + 1);

        // Re-applying the same rule must not write another op.
        db.set_transaction_category(txn.id, category.id).unwrap();
        assert_eq!(db.op_count().unwrap(), before + 1);
    }

    #[test]
    fn checkpoint_same_day_is_updated_in_place() {
        let db = db();
        let ledger = ledger(&db);
        let account = db
            .create_account(ledger, NewAccount::new("MB", AccountType::Bank, "VND"))
            .unwrap();
        let checkpoint = |balance_minor| NewCheckpoint {
            account_id: account.id,
            as_of: "2026-12-12".into(),
            balance_minor,
            currency: "VND".into(),
            source: "manual".into(),
            import_batch_id: None,
        };

        let first = db.insert_checkpoint(ledger, checkpoint(1_000_000)).unwrap();
        let second = db.insert_checkpoint(ledger, checkpoint(1_200_000)).unwrap();
        assert_eq!(first, second);
        assert_eq!(
            db.latest_checkpoint(account.id).unwrap(),
            Some(("2026-12-12".into(), 1_200_000, "VND".into()))
        );
    }

    #[test]
    fn op_log_is_appended_with_increasing_hlc() {
        let db = db();
        let ledger = ledger(&db);
        let account = db
            .create_account(
                ledger,
                NewAccount::new("Tiền mặt", AccountType::Cash, "VND"),
            )
            .unwrap();
        db.create_transaction(ledger, NewTransaction::new(account.id, 10_000))
            .unwrap();
        let last = db.last_hlc().unwrap().expect("hlc");
        let first = {
            let mut stmt = db
                .conn()
                .prepare("SELECT hlc FROM op_log ORDER BY seq ASC LIMIT 1")
                .unwrap();
            stmt.query_row([], |row| row.get::<_, String>(0)).unwrap()
        };
        assert!(first < last);
        assert!(db.op_count().unwrap() > 2);
    }

    #[test]
    fn duplicate_external_ref_is_rejected() {
        let db = db();
        let ledger = ledger(&db);
        let account = db
            .create_account(ledger, NewAccount::new("MB", AccountType::Bank, "VND"))
            .unwrap();
        db.create_transaction(
            ledger,
            NewTransaction::new(account.id, -10_000).external_ref("REF-1"),
        )
        .unwrap();
        let err = db
            .create_transaction(
                ledger,
                NewTransaction::new(account.id, -10_000).external_ref("REF-1"),
            )
            .unwrap_err();
        assert!(matches!(err, StorageError::Duplicate(_)));
    }

    #[test]
    fn merge_and_unmerge_restore_balance() {
        let db = db();
        let ledger = ledger(&db);
        let bank = db
            .create_account(ledger, NewAccount::new("MB", AccountType::Bank, "VND"))
            .unwrap();
        let email = db
            .create_transaction(
                ledger,
                NewTransaction::new(bank.id, -45_000)
                    .source(Source::Email)
                    .status(Status::Confirmed)
                    .external_ref("EMAIL-1"),
            )
            .unwrap();
        let wallet = db
            .create_transaction(
                ledger,
                NewTransaction::new(bank.id, -45_000)
                    .source(Source::Wallet)
                    .status(Status::Confirmed),
            )
            .unwrap();

        db.merge_transactions(email.id, wallet.id).unwrap();
        assert_eq!(db.account_balance(bank.id).unwrap(), -45_000);
        assert_eq!(
            db.query_transactions(ledger, &TxnQuery::default())
                .unwrap()
                .len(),
            1
        );

        db.unmerge_transaction(wallet.id).unwrap();
        assert_eq!(db.account_balance(bank.id).unwrap(), -90_000);
    }

    #[test]
    fn same_currency_transfer_links_both_legs() {
        let db = db();
        let ledger = ledger(&db);
        let a = db
            .create_account(ledger, NewAccount::new("MB", AccountType::Bank, "VND"))
            .unwrap();
        let b = db
            .create_account(ledger, NewAccount::new("MoMo", AccountType::Ewallet, "VND"))
            .unwrap();
        let out = db
            .create_transaction(
                ledger,
                NewTransaction::new(a.id, -100_000).status(Status::Confirmed),
            )
            .unwrap();
        let inn = db
            .create_transaction(
                ledger,
                NewTransaction::new(b.id, 100_000).status(Status::Confirmed),
            )
            .unwrap();
        let group = db.link_transfer(out.id, inn.id, true).unwrap();
        let from = db.get_transaction(out.id).unwrap().unwrap();
        let to = db.get_transaction(inn.id).unwrap().unwrap();
        assert_eq!(from.transfer_group_id, Some(group));
        assert_eq!(to.transfer_group_id, Some(group));
        assert!(!from.counts_toward_cashflow());
    }

    #[test]
    fn raw_event_ingest_is_idempotent() {
        let db = db();
        let ledger = ledger(&db);
        let event = NewRawEvent {
            ledger_id: ledger,
            source: "email".into(),
            sender: Some("mb@example.com".into()),
            external_id: Some("msg-1".into()),
            content_hash: "hash-1".into(),
            payload: "so du 1.000.000".into(),
            received_at: "2026-12-12T00:00:00.000000Z".into(),
            parser_id: Some("mbbank-email".into()),
            import_batch_id: None,
        };
        assert!(matches!(
            db.insert_raw_event(event.clone()).unwrap(),
            InsertOutcome::Inserted(_)
        ));
        assert!(matches!(
            db.insert_raw_event(event).unwrap(),
            InsertOutcome::Duplicate
        ));
        assert_eq!(db.raw_event_count(ledger).unwrap(), 1);
    }

    #[test]
    fn import_fingerprint_dedup_and_undo() {
        let db = db();
        let ledger = ledger(&db);
        let account = db
            .create_account(ledger, NewAccount::new("ACB", AccountType::Bank, "VND"))
            .unwrap();
        let batch = db
            .create_import_batch(
                ledger,
                NewImportBatch {
                    account_id: account.id,
                    source: "import".into(),
                    file_name: Some("acb.csv".into()),
                    file_hash: "filehash".into(),
                    profile_id: None,
                },
            )
            .unwrap();
        let txn = db
            .create_transaction(
                ledger,
                NewTransaction::new(account.id, -20_000)
                    .source(Source::Import)
                    .status(Status::Confirmed)
                    .import_batch(batch)
                    .import_fingerprint("fp-1"),
            )
            .unwrap();
        assert!(db.import_fingerprint_exists(account.id, "fp-1").unwrap());
        assert_eq!(db.account_balance(account.id).unwrap(), -20_000);

        assert_eq!(db.undo_import_batch(batch).unwrap(), 1);
        assert_eq!(db.account_balance(account.id).unwrap(), 0);
        assert_eq!(
            db.get_import_batch(batch).unwrap().unwrap().status,
            "undone"
        );
        let _ = txn;
    }

    #[test]
    fn wrong_key_is_rejected() {
        if !cfg!(feature = "sqlcipher") {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("xu.db");
        let key = generate_key_hex();
        {
            let db = Db::open(&path, &key).unwrap();
            db.create_ledger("test", "VND").unwrap();
        }
        let other = generate_key_hex();
        assert!(matches!(Db::open(&path, &other), Err(StorageError::BadKey)));
    }

    #[test]
    fn cross_currency_transfer_rate_is_persisted() {
        let db = db();
        let ledger = ledger(&db);
        let vnd = db
            .create_account(ledger, NewAccount::new("VND", AccountType::Bank, "VND"))
            .unwrap();
        let usd = db
            .create_account(ledger, NewAccount::new("USD", AccountType::Bank, "USD"))
            .unwrap();
        let out = db
            .create_transaction(ledger, NewTransaction::new(vnd.id, -2_500_000))
            .unwrap();
        let inn = db
            .create_transaction(
                ledger,
                NewTransaction::new(usd.id, 10_000).fx_rate(25_000, 1),
            )
            .unwrap();
        assert_eq!(inn.base_amount_minor, 2_500_000);
        assert!(
            validate_pair(
                -2_500_000,
                &Currency::vnd(),
                10_000,
                &Currency::new("USD").unwrap()
            )
            .is_ok()
        );
        db.link_transfer(out.id, inn.id, true).unwrap();
    }

    #[test]
    fn foreign_currency_is_converted_and_requires_rate() {
        let db = db();
        let ledger = ledger(&db);
        let vnd = db
            .create_account(ledger, NewAccount::new("Visa", AccountType::CreditCard, "VND"))
            .unwrap();
        let usd = db
            .create_account(ledger, NewAccount::new("USD", AccountType::Bank, "USD"))
            .unwrap();

        // USD on a VND account is allowed only with an explicit rate.
        let missing = db.create_transaction(
            ledger,
            NewTransaction::new(vnd.id, -1_000)
                .currency("USD")
                .status(Status::Confirmed),
        );
        assert!(missing.is_err());

        // $10.00 at 25.400,5 VND/USD = 254.005 VND.
        let usd_charge = db
            .create_transaction(
                ledger,
                NewTransaction::new(vnd.id, -1_000)
                    .currency("USD")
                    .fx_rate(50_801, 2)
                    .status(Status::Confirmed)
                    .occurred_date("2026-12-12"),
            )
            .unwrap();
        assert_eq!(usd_charge.amount_minor, -1_000);
        assert_eq!(usd_charge.currency, "USD");
        assert_eq!(usd_charge.base_amount_minor, -254_005);
        assert_eq!(usd_charge.fx_rate_num, Some(50_801));
        assert_eq!(usd_charge.fx_rate_den, Some(2));
        assert_eq!(db.account_balance(vnd.id).unwrap(), -254_005);
        // Rate is remembered for the day.
        assert_eq!(
            db.latest_fx_rate("USD", "VND", Some("2026-12-12")).unwrap(),
            Some((50_801, 2))
        );

        // Foreign accounts keep their own currency and need a rate too.
        assert!(
            db.create_transaction(ledger, NewTransaction::new(usd.id, 1_000))
                .is_err()
        );
        let cny = db
            .create_transaction(
                ledger,
                NewTransaction::new(usd.id, 1_000)
                    .currency("CNY")
                    .fx_rate(3_500, 1),
            );
        assert!(cny.is_err(), "USD account must not accept CNY rows");

        // A VND row on a VND account needs no rate and keeps base = amount.
        let plain = db
            .create_transaction(
                ledger,
                NewTransaction::new(vnd.id, -45_000).status(Status::Confirmed),
            )
            .unwrap();
        assert_eq!(plain.base_amount_minor, -45_000);
        assert_eq!(plain.fx_rate_num, None);
        assert_eq!(db.account_balance(vnd.id).unwrap(), -299_005);
    }

    #[test]
    fn details_are_persisted_and_merged() {
        use xu_domain::transaction::{DetailField, DetailItem, TransactionDetails};

        let db = db();
        let ledger = ledger(&db);
        let account = db
            .create_account(ledger, NewAccount::new("MB", AccountType::Bank, "VND"))
            .unwrap();
        let receipt = TransactionDetails {
            kind: Some("receipt".into()),
            items: vec![DetailItem {
                name: "Cà phê sữa".into(),
                quantity: Some("2".into()),
                unit_price_minor: Some(20_000),
                amount_minor: Some(40_000),
                vat_minor: Some(3_636),
                vat_rate: Some("10%".into()),
                discount_minor: Some(5_000),
                raw: Some("Cà phê sữa 2 20.000 40.000".into()),
            }],
            fields: vec![DetailField {
                label: "Cửa hàng".into(),
                value: "Quán A".into(),
            }],
            raw_text: Some("HÓA ĐƠN\nCà phê sữa 2 20.000 40.000".into()),
            source: Some("OCR vi-VN".into()),
        };
        let first = db
            .create_transaction(
                ledger,
                NewTransaction::new(account.id, -40_000)
                    .status(Status::Confirmed)
                    .details(receipt.clone()),
            )
            .unwrap();
        let loaded = db.get_transaction(first.id).unwrap().unwrap();
        let details = loaded.details().expect("details persisted");
        assert_eq!(details, receipt);
        assert!(loaded.details_json.is_some());

        let second = db
            .create_transaction(
                ledger,
                NewTransaction::new(account.id, -40_000)
                    .status(Status::Confirmed)
                    .details(TransactionDetails {
                        kind: Some("notification".into()),
                        fields: vec![DetailField {
                            label: "Nội dung".into(),
                            value: "Cà phê".into(),
                        }],
                        raw_text: Some("TK 1234 -40.000VND ND: Cà phê".into()),
                        ..Default::default()
                    }),
            )
            .unwrap();
        db.merge_transactions(first.id, second.id).unwrap();
        let merged = db
            .get_transaction(first.id)
            .unwrap()
            .unwrap()
            .details()
            .expect("merged details");
        assert_eq!(merged.kind.as_deref(), Some("receipt"));
        assert_eq!(merged.items.len(), 1);
        assert_eq!(merged.fields.len(), 2, "{:?}", merged.fields);
        let raw = merged.raw_text.expect("raw text");
        assert!(raw.contains("HÓA ĐƠN"), "{raw}");
        assert!(raw.contains("TK 1234"), "{raw}");
    }

    #[test]
    fn confirmed_unclassified_expenses_stay_reachable_for_classification() {
        let db = db();
        let ledger = ledger(&db);
        let account = db
            .create_account(ledger, NewAccount::new("MB", AccountType::Bank, "VND"))
            .unwrap();

        let pending = db
            .create_transaction(ledger, NewTransaction::new(account.id, -10_000))
            .unwrap();
        let approved_unclassified = db
            .create_transaction(
                ledger,
                NewTransaction::new(account.id, -20_000).status(Status::Confirmed),
            )
            .unwrap();
        let category = db.find_category(ledger, "Grab/Taxi").unwrap().unwrap();
        let approved_personal = db
            .create_transaction(
                ledger,
                NewTransaction::new(account.id, -30_000)
                    .status(Status::Confirmed)
                    .scope(ExpenseScope::Personal)
                    .category(category.id),
            )
            .unwrap();
        let approved_missing_category = db
            .create_transaction(
                ledger,
                NewTransaction::new(account.id, -35_000)
                    .status(Status::Confirmed)
                    .scope(ExpenseScope::Business),
            )
            .unwrap();
        let approved_income = db
            .create_transaction(
                ledger,
                NewTransaction::new(account.id, 50_000).status(Status::Confirmed),
            )
            .unwrap();
        let deleted = db
            .create_transaction(
                ledger,
                NewTransaction::new(account.id, -40_000).status(Status::Confirmed),
            )
            .unwrap();
        db.soft_delete_transaction(deleted.id).unwrap();

        // Pending rows belong to the pending list, not the confirmed bucket.
        let ids = |rows: Vec<Transaction>| rows.into_iter().map(|row| row.id).collect::<Vec<_>>();
        assert_eq!(
            ids(db.list_confirmed_unclassified(ledger, 100).unwrap()),
            vec![approved_unclassified.id, approved_missing_category.id]
        );

        db.confirm_transactions(&[pending.id]).unwrap();
        let listed = ids(db.list_confirmed_unclassified(ledger, 100).unwrap());
        assert_eq!(listed.len(), 3);
        assert!(listed[..2].contains(&pending.id));
        assert!(listed[..2].contains(&approved_unclassified.id));
        assert_eq!(listed[2], approved_missing_category.id);
        assert!(!listed.contains(&approved_personal.id));
        assert!(!listed.contains(&approved_income.id));
        assert!(!listed.contains(&deleted.id));

        // Classifying after approval removes the row from the bucket.
        db.set_transaction_scope(pending.id, Some(ExpenseScope::Business))
            .unwrap();
        assert!(ids(db.list_confirmed_unclassified(ledger, 100).unwrap()).contains(&pending.id));
        db.set_transaction_category(pending.id, category.id).unwrap();
        assert!(!ids(db.list_confirmed_unclassified(ledger, 100).unwrap()).contains(&pending.id));

        db.set_transaction_scope(approved_unclassified.id, Some(ExpenseScope::Personal))
            .unwrap();
        db.set_transaction_category(approved_unclassified.id, category.id)
            .unwrap();
        db.set_transaction_category(approved_missing_category.id, category.id)
            .unwrap();
        assert!(db.list_confirmed_unclassified(ledger, 100).unwrap().is_empty());
    }

    #[test]
    fn stores_receipt_image_for_live_transaction() {
        let db = db();
        let ledger = ledger(&db);
        let account = db
            .create_account(ledger, NewAccount::new("MB", AccountType::Bank, "VND"))
            .unwrap();
        let txn = db
            .create_transaction(ledger, NewTransaction::new(account.id, -20_000))
            .unwrap();
        let other = db
            .create_transaction(ledger, NewTransaction::new(account.id, -30_000))
            .unwrap();
        assert!(db
            .get_receipt_image(ledger, txn.id)
            .unwrap()
            .is_none());

        let bytes = b"RIFF....WEBPtest-bytes";
        let info = db
            .create_receipt_image(ledger, txn.id, "image/webp", 400, 300, bytes)
            .unwrap();
        assert_eq!(info.transaction_id, txn.id);
        assert_eq!(info.byte_size, bytes.len() as i64);

        let stored = db.get_receipt_image(ledger, txn.id).unwrap().unwrap();
        assert_eq!(stored.info.id, info.id);
        assert_eq!(stored.info.width, 400);
        assert_eq!(stored.info.height, 300);
        assert_eq!(stored.info.mime, "image/webp");
        assert_eq!(stored.data, bytes);

        let ids = db.receipt_image_transaction_ids(ledger).unwrap();
        assert!(ids.contains(&txn.id));
        assert!(!ids.contains(&other.id));

        // Unknown transaction and unknown ledger are rejected.
        assert!(db
            .create_receipt_image(ledger, uuid::Uuid::now_v7(), "image/webp", 1, 1, bytes)
            .is_err());
        let other_ledger = db.create_ledger("Sổ khác", "VND").unwrap().id;
        assert!(db
            .create_receipt_image(other_ledger, txn.id, "image/webp", 1, 1, bytes)
            .is_err());

        // Soft-deleted transactions cannot take new images; existing lookup stays scoped.
        db.soft_delete_transaction(txn.id).unwrap();
        assert!(db
            .create_receipt_image(ledger, txn.id, "image/webp", 1, 1, bytes)
            .is_err());
    }
}
