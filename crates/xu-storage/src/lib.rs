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
    Budget, Category, ImportBatch, InsertOutcome, Ledger, NewAccount, NewBudget, NewCheckpoint,
    NewImportBatch, NewImportProfile, NewRawEvent, NewRecurring, NewSourceProfile, NewTransaction,
    NewTransfer, ParseState, ParseStatus, ReceiptImage, ReceiptImageInfo, Recurring, SourceProfile,
    TransactionEdit, TxnOrder, TxnQuery, TxnSort,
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
        // Undo reuses the soft-delete lifecycle: the rows land in the trash and
        // can be restored individually without reopening the batch.
        let trash = db
            .query_transactions(
                ledger,
                &TxnQuery {
                    trashed: true,
                    limit: 100,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].id, txn.id);
        db.restore_transaction(txn.id).unwrap();
        assert_eq!(db.account_balance(account.id).unwrap(), -20_000);
        assert_eq!(
            db.get_import_batch(batch).unwrap().unwrap().status,
            "undone"
        );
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
            .create_account(
                ledger,
                NewAccount::new("Visa", AccountType::CreditCard, "VND"),
            )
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
        let cny = db.create_transaction(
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
        db.set_transaction_category(pending.id, category.id)
            .unwrap();
        assert!(!ids(db.list_confirmed_unclassified(ledger, 100).unwrap()).contains(&pending.id));

        db.set_transaction_scope(approved_unclassified.id, Some(ExpenseScope::Personal))
            .unwrap();
        db.set_transaction_category(approved_unclassified.id, category.id)
            .unwrap();
        db.set_transaction_category(approved_missing_category.id, category.id)
            .unwrap();
        assert!(
            db.list_confirmed_unclassified(ledger, 100)
                .unwrap()
                .is_empty()
        );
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
        assert!(db.get_receipt_image(ledger, txn.id).unwrap().is_none());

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
        assert!(
            db.create_receipt_image(ledger, uuid::Uuid::now_v7(), "image/webp", 1, 1, bytes)
                .is_err()
        );
        let other_ledger = db.create_ledger("Sổ khác", "VND").unwrap().id;
        assert!(
            db.create_receipt_image(other_ledger, txn.id, "image/webp", 1, 1, bytes)
                .is_err()
        );

        // Soft-deleted transactions cannot take new images; existing lookup stays scoped.
        db.soft_delete_transaction(txn.id).unwrap();
        assert!(
            db.create_receipt_image(ledger, txn.id, "image/webp", 1, 1, bytes)
                .is_err()
        );
    }

    #[test]
    fn receipt_image_replacement_and_delete_keep_latest_live() {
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
        let first_bytes = b"RIFF....WEBP-first";
        let second_bytes = b"RIFF....WEBP-second";
        let first = db
            .create_receipt_image(ledger, txn.id, "image/webp", 400, 300, first_bytes)
            .unwrap();
        db.create_receipt_image(ledger, other.id, "image/webp", 100, 100, b"other")
            .unwrap();

        // A failed replacement must keep the previous image active.
        let ops_before_failure = db.op_count().unwrap();
        assert!(
            db.replace_receipt_image(ledger, txn.id, "image/webp", 0, 10, second_bytes)
                .is_err()
        );
        assert_eq!(db.op_count().unwrap(), ops_before_failure);
        assert_eq!(
            db.get_receipt_image(ledger, txn.id)
                .unwrap()
                .unwrap()
                .info
                .id,
            first.id
        );

        // Atomic replace: the newest image becomes active, older ones are kept
        // in history only and never returned by lookups.
        let second = db
            .replace_receipt_image(ledger, txn.id, "image/webp", 800, 600, second_bytes)
            .unwrap();
        assert_ne!(second.id, first.id);
        let active = db.get_receipt_image(ledger, txn.id).unwrap().unwrap();
        assert_eq!(active.info.id, second.id);
        assert_eq!(active.info.width, 800);
        assert_eq!(active.info.height, 600);
        assert_eq!(active.data, second_bytes);
        let old_deleted: bool = db
            .conn()
            .query_row(
                "SELECT deleted_at IS NOT NULL FROM receipt_images WHERE id = ?1",
                [first.id.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        assert!(old_deleted);
        assert!(
            db.receipt_image_transaction_ids(ledger)
                .unwrap()
                .contains(&txn.id)
        );

        // Deleting removes only the live image and logs the change; repeating
        // is a no-op, and another transaction's photo stays untouched.
        let ops_before_delete = db.op_count().unwrap();
        assert_eq!(db.delete_receipt_images(ledger, txn.id).unwrap(), 1);
        assert_eq!(db.op_count().unwrap(), ops_before_delete + 1);
        assert!(db.get_receipt_image(ledger, txn.id).unwrap().is_none());
        let ids = db.receipt_image_transaction_ids(ledger).unwrap();
        assert!(!ids.contains(&txn.id));
        assert!(ids.contains(&other.id));
        assert_eq!(db.delete_receipt_images(ledger, txn.id).unwrap(), 0);
        assert_eq!(db.op_count().unwrap(), ops_before_delete + 1);

        // A deleted photo can be re-added later as a new live image.
        let third = db
            .create_receipt_image(ledger, txn.id, "image/webp", 200, 100, first_bytes)
            .unwrap();
        assert_eq!(
            db.get_receipt_image(ledger, txn.id)
                .unwrap()
                .unwrap()
                .info
                .id,
            third.id
        );
    }

    #[test]
    fn update_transaction_recomputes_base_and_logs_patch() {
        let db = db();
        let ledger = ledger(&db);
        let account = db
            .create_account(
                ledger,
                NewAccount {
                    name: "MB".into(),
                    account_type: AccountType::Bank,
                    currency: "VND".into(),
                    opening_balance_minor: 500_000,
                    opening_date: "2026-12-01".into(),
                    institution: Some("MB".into()),
                    last4: Some("1234".into()),
                },
            )
            .unwrap();
        let category = db.find_category(ledger, "Cà phê").unwrap().unwrap();
        let txn = db
            .create_transaction(
                ledger,
                NewTransaction::new(account.id, -45_000)
                    .status(Status::Confirmed)
                    .occurred_date("2026-12-10"),
            )
            .unwrap();
        let before = db.op_count().unwrap();
        let edit =
            |amount_minor, currency: Option<&str>, rate: Option<(i64, i64)>| TransactionEdit {
                account_id: account.id,
                amount_minor,
                currency: currency.map(str::to_string),
                fx_rate_num: rate.map(|r| r.0),
                fx_rate_den: rate.map(|r| r.1),
                occurred_date: "2026-12-12".into(),
                category_id: Some(category.id),
                note: Some("Cà phê sửa".into()),
                details: None,
                scope: Some(ExpenseScope::Personal),
                business_party: None,
                invoice_number: None,
                vat_minor: None,
                reimbursable: false,
            };
        let updated = db
            .update_transaction(txn.id, edit(-60_000, None, None))
            .unwrap();
        assert_eq!(updated.amount_minor, -60_000);
        assert_eq!(updated.currency, "VND");
        assert_eq!(updated.base_amount_minor, -60_000);
        assert_eq!(updated.occurred_date, "2026-12-12");
        assert_eq!(updated.category_id, Some(category.id));
        assert_eq!(updated.note.as_deref(), Some("Cà phê sửa"));
        assert!(updated.occurred_at.starts_with("2026-12-12T"));
        assert_eq!(updated.occurred_at.len(), 27);
        assert_eq!(db.account_balance(account.id).unwrap(), 440_000);
        assert_eq!(db.op_count().unwrap(), before + 1);

        // Switch the same row to a USD charge: base must be recomputed and
        // the manual rate remembered for the day.
        let usd = db
            .update_transaction(txn.id, edit(-2_000, Some("USD"), Some((25_400, 1))))
            .unwrap();
        assert_eq!(usd.currency, "USD");
        assert_eq!(usd.base_amount_minor, -508_000);
        assert_eq!(db.account_balance(account.id).unwrap(), 500_000 - 508_000);
        assert_eq!(
            db.latest_fx_rate("USD", "VND", Some("2026-12-12")).unwrap(),
            Some((25_400, 1))
        );

        // Missing rate, wrong account and zero amounts are rejected.
        assert!(
            db.update_transaction(txn.id, edit(-2_000, Some("USD"), None))
                .is_err()
        );
        assert!(
            db.update_transaction(txn.id, edit(0, Some("VND"), None))
                .is_err()
        );
        let mut wrong = edit(-1_000, None, None);
        wrong.account_id = uuid::Uuid::now_v7();
        assert!(db.update_transaction(txn.id, wrong).is_err());
    }

    #[test]
    fn query_search_filters_and_counts() {
        let db = db();
        let ledger = ledger(&db);
        let account = db
            .create_account(ledger, NewAccount::new("MB Bank", AccountType::Bank, "VND"))
            .unwrap();
        let other = db
            .create_account(ledger, NewAccount::new("MoMo", AccountType::Ewallet, "VND"))
            .unwrap();
        let cafe = db.find_category(ledger, "Cà phê").unwrap().unwrap();
        let mk = |account_id, amount, note: &str, status| {
            db.create_transaction(
                ledger,
                NewTransaction::new(account_id, amount)
                    .note(note)
                    .status(status)
                    .occurred_date("2026-12-12"),
            )
            .unwrap()
        };
        let a = mk(account.id, -25_000, "Cà phê sáng", Status::Confirmed);
        let _b = mk(account.id, -50_000, "Xăng xe", Status::Pending);
        let c = mk(account.id, 5_000_000, "Lương tháng 12", Status::Confirmed);
        let d = mk(other.id, -30_000, "Cà phê chiều", Status::Confirmed);
        for id in [a.id, d.id] {
            db.set_transaction_category(id, cafe.id).unwrap();
        }
        db.create_receipt_image(ledger, a.id, "image/webp", 10, 10, b"img")
            .unwrap();
        let extra = mk(account.id, -25_000, "Cà phê sáng", Status::Confirmed);
        db.merge_transactions(a.id, extra.id).unwrap();

        let ids = |q: &TxnQuery| -> Vec<uuid::Uuid> {
            db.query_transactions(ledger, q)
                .unwrap()
                .into_iter()
                .map(|t| t.id)
                .collect()
        };
        let cafe_q = TxnQuery {
            text: Some("CÀ PHÊ".into()),
            ..Default::default()
        };
        // SQLite LIKE is ASCII-case-insensitive only; use the exact case.
        assert!(ids(&cafe_q).is_empty());
        let cafe_q = TxnQuery {
            text: Some("Cà phê".into()),
            ..Default::default()
        };
        let found = ids(&cafe_q);
        assert_eq!(found.len(), 2);
        assert!(found.contains(&a.id) && found.contains(&d.id));
        assert_eq!(db.count_transactions(ledger, &cafe_q).unwrap(), 2);

        let page = ids(&TxnQuery {
            text: Some("Cà phê".into()),
            limit: 1,
            offset: 1,
            ..Default::default()
        });
        assert_eq!(page.len(), 1);
        assert_eq!(db.count_transactions(ledger, &cafe_q).unwrap(), 2);

        // Text search covers the account name too.
        let by_account = ids(&TxnQuery {
            text: Some("MoMo".into()),
            ..Default::default()
        });
        assert_eq!(by_account, vec![d.id]);

        let uncategorized = ids(&TxnQuery {
            uncategorized: true,
            ..Default::default()
        });
        assert_eq!(uncategorized.len(), 2);
        assert!(!uncategorized.contains(&a.id));
        assert!(!uncategorized.contains(&extra.id));

        let with_image = ids(&TxnQuery {
            has_image: true,
            ..Default::default()
        });
        assert_eq!(with_image, vec![a.id]);

        let merged = ids(&TxnQuery {
            merged: true,
            ..Default::default()
        });
        assert_eq!(merged, vec![extra.id]);
        let all_live = ids(&TxnQuery {
            limit: 100,
            ..Default::default()
        });
        assert_eq!(all_live.len(), 4);
        assert!(!all_live.contains(&extra.id));

        let by_status = db
            .count_transactions(
                ledger,
                &TxnQuery {
                    status: Some(Status::Confirmed),
                    account_id: Some(account.id),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(by_status, 2);
        let _ = c;
    }

    #[test]
    fn transaction_sort_trash_and_restore() {
        let db = db();
        let ledger = ledger(&db);
        let account = db
            .create_account(ledger, NewAccount::new("MB Bank", AccountType::Bank, "VND"))
            .unwrap();
        let mk =
            |amount, currency: Option<&str>, rate: Option<(i64, i64)>, date: &str, at: &str| {
                let mut builder = NewTransaction::new(account.id, amount)
                    .status(Status::Confirmed)
                    .occurred_date(date)
                    .occurred_at(at);
                if let Some(code) = currency {
                    builder = builder.currency(code);
                }
                if let Some((num, den)) = rate {
                    builder = builder.fx_rate(num, den);
                }
                db.create_transaction(ledger, builder).unwrap()
            };
        let a = mk(
            -50_000,
            None,
            None,
            "2026-12-10",
            "2026-12-10T09:00:00.000000Z",
        );
        let b = mk(
            -200_000,
            None,
            None,
            "2026-12-12",
            "2026-12-12T08:00:00.000000Z",
        );
        let c = mk(
            5_000_000,
            None,
            None,
            "2026-12-11",
            "2026-12-11T12:00:00.000000Z",
        );
        let d = mk(
            -1_000,
            Some("USD"),
            Some((25_400, 1)),
            "2026-12-09",
            "2026-12-09T07:00:00.000000Z",
        );
        let e = mk(
            -200_000,
            None,
            None,
            "2026-12-12",
            "2026-12-12T17:00:00.000000Z",
        );
        // Sorting by amount uses the VND base value, not the raw foreign amount.
        assert_eq!(d.amount_minor, -1_000);
        assert_eq!(d.base_amount_minor, -254_000);

        let ids = |q: &TxnQuery| -> Vec<uuid::Uuid> {
            db.query_transactions(ledger, q)
                .unwrap()
                .into_iter()
                .map(|t| t.id)
                .collect()
        };
        let by_date_desc = TxnQuery {
            limit: 100,
            ..Default::default()
        };
        assert_eq!(ids(&by_date_desc), vec![e.id, b.id, c.id, a.id, d.id]);
        let by_date_asc = TxnQuery {
            sort: TxnSort::Date,
            order: TxnOrder::Asc,
            limit: 100,
            ..Default::default()
        };
        assert_eq!(ids(&by_date_asc), vec![d.id, a.id, c.id, b.id, e.id]);
        let by_amount_desc = TxnQuery {
            sort: TxnSort::Amount,
            order: TxnOrder::Desc,
            limit: 100,
            ..Default::default()
        };
        assert_eq!(ids(&by_amount_desc), vec![c.id, d.id, e.id, b.id, a.id]);
        let by_amount_asc = TxnQuery {
            sort: TxnSort::Amount,
            order: TxnOrder::Asc,
            limit: 100,
            ..Default::default()
        };
        assert_eq!(ids(&by_amount_asc), vec![a.id, b.id, e.id, d.id, c.id]);
        assert_eq!(db.count_transactions(ledger, &by_amount_desc).unwrap(), 5);

        // Soft delete -> only in the trash -> restore back to live.
        let total_before = 5_000_000 - 50_000 - 200_000 - 254_000 - 200_000;
        assert_eq!(db.account_balance(account.id).unwrap(), total_before);
        let ops_before_delete = db.op_count().unwrap();
        db.soft_delete_transaction(b.id).unwrap();
        assert_eq!(db.op_count().unwrap(), ops_before_delete + 1);
        assert_eq!(
            db.account_balance(account.id).unwrap(),
            total_before + 200_000
        );
        assert_eq!(ids(&by_date_desc), vec![e.id, c.id, a.id, d.id]);
        let trash_q = TxnQuery {
            trashed: true,
            limit: 100,
            ..Default::default()
        };
        assert_eq!(ids(&trash_q), vec![b.id]);
        assert_eq!(db.count_transactions(ledger, &trash_q).unwrap(), 1);
        // Trash rows keep working with filters and paging.
        assert!(
            ids(&TxnQuery {
                trashed: true,
                text: Some("MB Bank".into()),
                limit: 100,
                ..Default::default()
            })
            .contains(&b.id)
        );
        assert!(
            ids(&TxnQuery {
                trashed: true,
                offset: 1,
                limit: 100,
                ..Default::default()
            })
            .is_empty()
        );

        db.restore_transaction(b.id).unwrap();
        assert_eq!(db.account_balance(account.id).unwrap(), total_before);
        assert!(ids(&trash_q).is_empty());
        assert_eq!(ids(&by_date_desc), vec![e.id, b.id, c.id, a.id, d.id]);
        // Restoring a live row is a no-op and writes no op.
        let ops_after_restore = db.op_count().unwrap();
        assert_eq!(ops_after_restore, ops_before_delete + 2);
        db.restore_transaction(b.id).unwrap();
        assert_eq!(db.op_count().unwrap(), ops_after_restore);

        // Op log records create, delete and restore for this row.
        let actions: Vec<String> = {
            let mut stmt = db
                .conn()
                .prepare(
                    "SELECT op FROM op_log
                     WHERE entity = 'transaction' AND entity_id = ?1
                     ORDER BY seq ASC",
                )
                .unwrap();
            let rows = stmt
                .query_map([b.id.to_string()], |row| row.get::<_, String>(0))
                .unwrap();
            rows.collect::<std::result::Result<Vec<_>, _>>().unwrap()
        };
        assert_eq!(actions, vec!["create", "delete", "restore"]);

        // Merged rows have their own lifecycle: they never appear in the trash
        // and a plain restore refuses them; unmerge brings the row back live.
        db.merge_transactions(a.id, e.id).unwrap();
        assert!(ids(&trash_q).is_empty());
        let merged_q = TxnQuery {
            merged: true,
            limit: 100,
            ..Default::default()
        };
        assert_eq!(ids(&merged_q), vec![e.id]);
        let ops_before_refused = db.op_count().unwrap();
        assert!(db.restore_transaction(e.id).is_err());
        assert_eq!(db.op_count().unwrap(), ops_before_refused);
        assert_eq!(
            db.get_transaction(e.id)
                .unwrap()
                .unwrap()
                .deleted_at
                .is_some(),
            true
        );
        db.unmerge_transaction(e.id).unwrap();
        assert!(ids(&merged_q).is_empty());
        assert!(ids(&by_date_desc).contains(&e.id));

        // Unknown ids are reported as not found.
        assert!(matches!(
            db.restore_transaction(uuid::Uuid::now_v7()),
            Err(StorageError::NotFound(_))
        ));
    }

    #[test]
    fn transfer_creates_two_confirmed_legs_and_can_be_unlinked() {
        let db = db();
        let ledger = ledger(&db);
        let from = db
            .create_account(
                ledger,
                NewAccount {
                    name: "MB".into(),
                    account_type: AccountType::Bank,
                    currency: "VND".into(),
                    opening_balance_minor: 1_000_000,
                    opening_date: "2026-12-01".into(),
                    institution: None,
                    last4: None,
                },
            )
            .unwrap();
        let to = db
            .create_account(
                ledger,
                NewAccount {
                    name: "MoMo".into(),
                    account_type: AccountType::Ewallet,
                    currency: "VND".into(),
                    opening_balance_minor: 200_000,
                    opening_date: "2026-12-01".into(),
                    institution: None,
                    last4: None,
                },
            )
            .unwrap();

        // Mismatched same-currency legs must not create any row.
        let before = db.count_transactions(ledger, &TxnQuery::default()).unwrap();
        let bad = db.create_transfer(
            ledger,
            NewTransfer {
                from_account_id: from.id,
                to_account_id: to.id,
                from_amount_minor: -100_000,
                to_amount_minor: 90_000,
                occurred_date: "2026-12-12".into(),
                note: None,
            },
        );
        assert!(bad.is_err());
        assert_eq!(
            db.count_transactions(ledger, &TxnQuery::default()).unwrap(),
            before
        );

        let (out, inn, group_id) = db
            .create_transfer(
                ledger,
                NewTransfer {
                    from_account_id: from.id,
                    to_account_id: to.id,
                    from_amount_minor: -200_000,
                    to_amount_minor: 200_000,
                    occurred_date: "2026-12-12".into(),
                    note: Some("nạp ví".into()),
                },
            )
            .unwrap();
        assert_eq!(out.status, Status::Confirmed);
        assert_eq!(inn.status, Status::Confirmed);
        assert_eq!(out.transfer_group_id, Some(group_id));
        assert_eq!(inn.transfer_group_id, Some(group_id));
        assert_eq!(out.category_id, None);
        assert_eq!(db.account_balance(from.id).unwrap(), 800_000);
        assert_eq!(db.account_balance(to.id).unwrap(), 400_000);
        let group_status: String = db
            .conn()
            .query_row(
                "SELECT status FROM transfer_groups WHERE id = ?1",
                [group_id.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(group_status, "confirmed");

        // A linked leg cannot be edited or deleted until unlinked.
        let edit = TransactionEdit {
            account_id: from.id,
            amount_minor: -150_000,
            currency: None,
            fx_rate_num: None,
            fx_rate_den: None,
            occurred_date: "2026-12-12".into(),
            category_id: None,
            note: None,
            details: None,
            scope: None,
            business_party: None,
            invoice_number: None,
            vat_minor: None,
            reimbursable: false,
        };
        assert!(db.update_transaction(out.id, edit.clone()).is_err());
        assert!(db.soft_delete_transaction(out.id).is_err());

        assert_eq!(db.unlink_transfer(out.id).unwrap(), 2);
        assert_eq!(
            db.get_transaction(out.id)
                .unwrap()
                .unwrap()
                .transfer_group_id,
            None
        );
        assert!(db.update_transaction(out.id, edit).is_ok());
        assert_eq!(db.account_balance(from.id).unwrap(), 850_000);

        // Cross-currency transfer: VND -> USD, rate derived and base stored.
        let usd = db
            .create_account(ledger, NewAccount::new("USD", AccountType::Bank, "USD"))
            .unwrap();
        let (vnd_leg, usd_leg, _) = db
            .create_transfer(
                ledger,
                NewTransfer {
                    from_account_id: from.id,
                    to_account_id: usd.id,
                    from_amount_minor: -2_540_000,
                    to_amount_minor: 10_000,
                    occurred_date: "2026-12-13".into(),
                    note: None,
                },
            )
            .unwrap();
        assert_eq!(vnd_leg.base_amount_minor, -2_540_000);
        assert_eq!(usd_leg.currency, "USD");
        assert_eq!(usd_leg.base_amount_minor, 2_540_000);
        assert_eq!(usd_leg.fx_rate_num, Some(25_400));
        assert_eq!(usd_leg.fx_rate_den, Some(1));
        assert_eq!(db.account_balance(usd.id).unwrap(), 10_000);
    }

    #[test]
    fn category_update_and_delete_guard() {
        let db = db();
        let ledger = ledger(&db);
        let account = db
            .create_account(ledger, NewAccount::new("MB", AccountType::Bank, "VND"))
            .unwrap();
        let parent = db
            .create_category(ledger, "Du lịch", "expense", None, 100)
            .unwrap();
        let child = db
            .create_category_scoped(
                ledger,
                "Vé máy bay nội địa",
                "expense",
                Some(parent.id),
                101,
                Some("personal"),
            )
            .unwrap();
        let renamed = db
            .update_category(
                child.id,
                "Vé tàu",
                "expense",
                Some(parent.id),
                Some("personal"),
            )
            .unwrap();
        assert_eq!(renamed.name, "Vé tàu");
        assert_eq!(db.get_category(child.id).unwrap().unwrap().name, "Vé tàu");

        // In use by a transaction → blocked.
        let txn = db
            .create_transaction(
                ledger,
                NewTransaction::new(account.id, -100_000)
                    .category(child.id)
                    .status(Status::Confirmed),
            )
            .unwrap();
        assert!(db.delete_category(child.id).is_err());
        db.soft_delete_transaction(txn.id).unwrap();
        // Used as a parent → blocked until the child is gone.
        assert!(db.delete_category(parent.id).is_err());
        db.delete_category(child.id).unwrap();
        assert!(db.get_category(child.id).unwrap().is_none());
        db.delete_category(parent.id).unwrap();

        // A category used by a budget cannot be deleted.
        let budget_cat = db
            .create_category(ledger, "Ăn uống ngoài", "expense", None, 102)
            .unwrap();
        db.create_budget(
            ledger,
            NewBudget {
                category_id: Some(budget_cat.id),
                period: "monthly".into(),
                start_date: "2026-12-01".into(),
                limit_minor: 1_000_000,
                currency: "VND".into(),
                rollover: false,
            },
        )
        .unwrap();
        assert!(db.delete_category(budget_cat.id).is_err());
    }

    #[test]
    fn account_update_keeps_currency_and_recomputes_balance() {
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
        db.create_transaction(
            ledger,
            NewTransaction::new(account.id, -100_000).status(Status::Confirmed),
        )
        .unwrap();
        let updated = db
            .update_account(
                account.id,
                "MB Visa",
                AccountType::CreditCard,
                2_000_000,
                "2026-11-01",
                Some("Ngân hàng MB".into()),
                Some("9999".into()),
            )
            .unwrap();
        assert_eq!(updated.name, "MB Visa");
        assert_eq!(updated.currency, "VND");
        assert_eq!(updated.account_type, AccountType::CreditCard);
        assert_eq!(updated.opening_balance_minor, 2_000_000);
        assert_eq!(updated.opening_date, "2026-11-01");
        assert_eq!(updated.institution.as_deref(), Some("Ngân hàng MB"));
        assert_eq!(updated.last4.as_deref(), Some("9999"));
        assert_eq!(db.account_balance(account.id).unwrap(), 1_900_000);
        assert!(
            db.update_account(
                account.id,
                " ",
                AccountType::Bank,
                0,
                "2026-12-01",
                None,
                None
            )
            .is_err()
        );
    }

    #[test]
    fn budget_crud_and_validation() {
        let db = db();
        let ledger = ledger(&db);
        let food = db.find_category(ledger, "Đi chợ").unwrap().unwrap();
        let mut new = NewBudget {
            category_id: Some(food.id),
            period: "monthly".into(),
            start_date: "2026-12-01".into(),
            limit_minor: 2_000_000,
            currency: "VND".into(),
            rollover: false,
        };
        let budget = db.create_budget(ledger, new.clone()).unwrap();
        assert_eq!(budget.limit_minor, 2_000_000);
        assert_eq!(db.list_budgets(ledger).unwrap().len(), 1);

        // Same category + same start month duplicates are rejected.
        new.start_date = "2026-12-01".into();
        assert!(db.create_budget(ledger, new.clone()).is_err());
        // Monthly budgets must start on the 1st.
        new.start_date = "2026-11-15".into();
        assert!(db.create_budget(ledger, new.clone()).is_err());
        // Income categories cannot be budgeted.
        let salary = db.find_category(ledger, "Lương").unwrap().unwrap();
        new.category_id = Some(salary.id);
        new.start_date = "2026-11-01".into();
        assert!(db.create_budget(ledger, new.clone()).is_err());
        // Non-VND currency is rejected.
        new.category_id = None;
        new.currency = "USD".into();
        assert!(db.create_budget(ledger, new.clone()).is_err());

        let updated = db
            .update_budget(budget.id, Some(food.id), "2026-12-01", 3_000_000)
            .unwrap();
        assert_eq!(updated.limit_minor, 3_000_000);
        assert_eq!(
            db.get_budget(budget.id).unwrap().unwrap().limit_minor,
            3_000_000
        );
        db.delete_budget(budget.id).unwrap();
        assert!(db.get_budget(budget.id).unwrap().is_none());
        assert!(db.list_budgets(ledger).unwrap().is_empty());
    }

    #[test]
    fn recurring_rule_posts_pending_occurrences_and_advances() {
        let db = db();
        let ledger = ledger(&db);
        let account = db
            .create_account(ledger, NewAccount::new("MB", AccountType::Bank, "VND"))
            .unwrap();
        let bill = db.find_category(ledger, "Internet").unwrap().unwrap();
        let rule = db
            .create_recurring(
                ledger,
                NewRecurring {
                    name: "Internet FPT".into(),
                    account_id: account.id,
                    category_id: Some(bill.id),
                    amount_minor: -220_000,
                    rrule: "FREQ=MONTHLY".into(),
                    next_due: "2026-10-15".into(),
                },
            )
            .unwrap();
        assert_eq!(rule.status, "active");
        assert_eq!(db.recurring_due_count(ledger, "2026-12-26").unwrap(), 1);
        assert_eq!(
            db.recurring_forecast_minor(ledger, "2026-12-01", "2026-12-31")
                .unwrap(),
            220_000
        );

        let posted = db.post_due_recurring(ledger, "2026-12-26").unwrap();
        assert_eq!(posted.len(), 3, "Oct, Nov, Dec");
        assert!(posted.iter().all(|t| t.status == Status::Pending));
        assert_eq!(
            posted
                .iter()
                .map(|t| t.occurred_date.as_str())
                .collect::<Vec<_>>(),
            vec!["2026-10-15", "2026-11-15", "2026-12-15"]
        );
        assert!(posted.iter().all(|t| t.category_id == Some(bill.id)));
        assert_eq!(db.pending_count(ledger).unwrap(), 3);
        assert_eq!(
            db.account_balance(account.id).unwrap(),
            0,
            "pending excluded"
        );
        let advanced = db.get_recurring(rule.id).unwrap().unwrap();
        assert_eq!(advanced.next_due, "2027-01-15");
        assert_eq!(
            db.post_due_recurring(ledger, "2026-12-26").unwrap().len(),
            0
        );

        db.set_recurring_status(rule.id, "paused").unwrap();
        assert_eq!(db.recurring_due_count(ledger, "2026-12-26").unwrap(), 0);
        assert!(db.set_recurring_status(rule.id, "weird").is_err());
        let updated = db
            .update_recurring(
                rule.id,
                "Internet Viettel".into(),
                account.id,
                Some(bill.id),
                -230_000,
                "FREQ=MONTHLY;INTERVAL=2".into(),
                "2027-01-15",
            )
            .unwrap();
        assert_eq!(updated.name, "Internet Viettel");
        assert_eq!(updated.amount_minor, -230_000);
        db.delete_recurring(rule.id).unwrap();
        assert!(db.get_recurring(rule.id).unwrap().is_none());
    }

    fn seed_legacy_db(path: &std::path::Path, key_hex: &str, version: i64) {
        let conn = rusqlite::Connection::open(path).unwrap();
        conn.execute_batch(&format!("PRAGMA key = \"x'{key_hex}'\";"))
            .unwrap();
        migrations::apply_until(&conn, version).unwrap();
    }

    #[test]
    fn migration_v5_to_v6_snapshots_and_applies_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.db");
        let key = generate_key_hex();
        seed_legacy_db(&path, &key, 5);

        let db = Db::open(&path, &key).unwrap();
        assert_eq!(migrations::current_version(db.conn()).unwrap(), 6);

        let ledger = ledger(&db);
        let categories = db.list_categories(ledger).unwrap();
        assert!(categories.iter().all(|category| !category.is_hidden));
        let budget = db
            .create_budget(
                ledger,
                NewBudget {
                    category_id: None,
                    period: "monthly".into(),
                    start_date: "2026-12-01".into(),
                    limit_minor: 1_000_000,
                    currency: "VND".into(),
                    rollover: false,
                },
            )
            .unwrap();
        assert_eq!(budget.scope, "all");
        let transfer_columns: Vec<(String, String)> = db
            .conn()
            .prepare("SELECT name, dflt_value FROM pragma_table_info('transfer_groups') WHERE name IN ('kind', 'count_in_report') ORDER BY name")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap();
        assert_eq!(
            transfer_columns,
            vec![
                ("count_in_report".to_string(), "0".to_string()),
                ("kind".to_string(), "'internal'".to_string()),
            ]
        );

        let backup_dir = dir.path().join("backups");
        let snapshots: Vec<_> = std::fs::read_dir(&backup_dir)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                name.starts_with("pre-migrate-v5-to-v6-") && name.ends_with(".db")
            })
            .collect();
        assert_eq!(snapshots.len(), 1, "one pre-migration snapshot");
        let snapshot = rusqlite::Connection::open(&snapshots[0]).unwrap();
        snapshot
            .execute_batch(&format!("PRAGMA key = \"x'{key}'\";"))
            .unwrap();
        assert_eq!(migrations::current_version(&snapshot).unwrap(), 5);
    }

    #[test]
    fn failed_pre_migration_snapshot_keeps_schema_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.db");
        let key = generate_key_hex();
        seed_legacy_db(&path, &key, 5);
        // A regular file where the `backups` directory should be makes the
        // snapshot fail before any migration runs.
        std::fs::write(dir.path().join("backups"), b"not a directory").unwrap();

        let error = Db::open(&path, &key).err().expect("open must fail");
        assert!(
            error.to_string().contains("backup"),
            "unexpected error: {error}"
        );

        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(&format!("PRAGMA key = \"x'{key}'\";"))
            .unwrap();
        assert_eq!(migrations::current_version(&conn).unwrap(), 5);
        let has_hidden: i64 = conn
            .query_row(
                "SELECT count(*) FROM pragma_table_info('categories') WHERE name = 'is_hidden'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(has_hidden, 0, "schema v6 must not be applied");
    }
}
