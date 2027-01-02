//! Integration test for deleting an account that has transactions, filters
//! and user access rights
use std::str::FromStr;

use finql::datatypes::{Asset, CashAmount, CashFlow, Currency, Transaction, TransactionType};
use time::{Date, Month};

use qualinvest_core::accounts::{Account, AccountHandler};
use qualinvest_core::database::DatabaseHandler;
use qualinvest_core::filter::{Filter, FilterHandler};
use qualinvest_core::user::{User, UserHandler};

/// Seed an account with a transaction (including a related document), a
/// filter and a user access right, then delete the account and check that
/// all related data is removed, while the user survives.
async fn delete_account_with_data(db: &dyn DatabaseHandler, broker: &str) {
    let account_name = "delete-account-test";
    let other_account_name = "delete-account-test-other";
    // Clean up leftovers of an earlier aborted run (relevant for shared databases)
    for name in [account_name, other_account_name] {
        let probe = Account {
            id: None,
            broker: broker.to_string(),
            account_name: name.to_string(),
        };
        if let Ok(id) = db.get_account_id(&probe).await {
            let _ = db.delete_account(id).await;
        }
    }

    // Currency as FK target for the cash currency of the transaction
    let mut currency = Currency::from_str("EUR").unwrap();
    currency.id = db.get_asset_id(&Asset::Currency(currency.clone())).await;
    if currency.id.is_none() {
        let currency_id = db
            .insert_asset(&Asset::Currency(currency.clone()))
            .await
            .unwrap();
        currency.id = Some(currency_id);
    }

    // User with access to the account
    let user = User {
        id: None,
        name: format!("{broker}-user"),
        display: Some("Test user".to_string()),
        is_admin: false,
    };
    let user_id = match db.get_user_id(&user.name).await {
        Some(id) => id,
        None => db.insert_user(&user, "secret").await.unwrap(),
    };

    let account = Account {
        id: None,
        broker: broker.to_string(),
        account_name: account_name.to_string(),
    };
    let account_id = db.insert_account_if_new(&account).await.unwrap();
    db.add_account_right(user_id, account_id).await.unwrap();

    let transaction = Transaction {
        id: None,
        transaction_type: TransactionType::Cash,
        cash_flow: CashFlow {
            amount: CashAmount {
                amount: 100.0,
                currency: currency.clone(),
            },
            date: Date::from_calendar_date(2024, Month::January, 15).unwrap(),
        },
        note: Some("delete account test".to_string()),
    };
    let transaction_id = db.insert_transaction(&transaction).await.unwrap();
    db.add_transaction_to_account(account_id, transaction_id)
        .await
        .unwrap();
    db.insert_doc(
        &[transaction_id],
        "delete-account-test-hash",
        "/tmp/delete-account-test.pdf",
    )
    .await
    .unwrap();
    db.insert_filter(&Filter {
        name: "test-filter".to_string(),
        account_id,
        search_string: "REWE".to_string(),
    })
    .await
    .unwrap();

    // Second account holding a transaction that refers to the transaction of
    // the first account via `related_trans`
    let other_account = Account {
        id: None,
        broker: broker.to_string(),
        account_name: other_account_name.to_string(),
    };
    let other_account_id = db.insert_account_if_new(&other_account).await.unwrap();
    let referring_transaction = Transaction {
        id: None,
        transaction_type: TransactionType::Fee {
            transaction_ref: Some(transaction_id),
        },
        cash_flow: CashFlow {
            amount: CashAmount {
                amount: 5.0,
                currency: currency.clone(),
            },
            date: Date::from_calendar_date(2024, Month::January, 16).unwrap(),
        },
        note: Some("referring transaction".to_string()),
    };
    let referring_transaction_id = db.insert_transaction(&referring_transaction).await.unwrap();
    db.add_transaction_to_account(other_account_id, referring_transaction_id)
        .await
        .unwrap();

    // Sanity check: all data is in place
    assert_eq!(
        db.get_all_transactions_with_account(account_id)
            .await
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        db.get_filters_by_account(account_id).await.unwrap().len(),
        1
    );
    // Sanity check: the referring transaction points to the transaction that
    // is going to be deleted
    match db
        .get_transaction_by_id(referring_transaction_id)
        .await
        .unwrap()
        .transaction_type
    {
        TransactionType::Fee { transaction_ref } => {
            assert_eq!(transaction_ref, Some(transaction_id));
        }
        other => panic!("unexpected transaction type: {:?}", other),
    }
    assert_eq!(
        db.get_user_ids_for_account(account_id).await.unwrap(),
        vec![user_id]
    );
    assert_eq!(
        db.lookup_hash("delete-account-test-hash").await.unwrap().0,
        vec![transaction_id]
    );

    db.delete_account(account_id).await.unwrap();

    // All related data must be gone, but the user must survive
    assert!(
        !db.get_all_account_ids()
            .await
            .unwrap()
            .contains(&account_id)
    );
    assert!(
        db.get_all_transactions_with_account(account_id)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        db.get_filters_by_account(account_id)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        db.get_user_ids_for_account(account_id)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        db.lookup_hash("delete-account-test-hash")
            .await
            .unwrap()
            .0
            .is_empty()
    );
    assert!(db.get_transaction_by_id(transaction_id).await.is_err());
    assert!(db.get_user_by_id(user_id).await.is_some());

    // The referring transaction in the other account must survive, but its
    // reference must have been removed
    match db
        .get_transaction_by_id(referring_transaction_id)
        .await
        .unwrap()
        .transaction_type
    {
        TransactionType::Fee { transaction_ref } => {
            assert_eq!(transaction_ref, None);
        }
        other => panic!("unexpected transaction type: {:?}", other),
    }

    // Clean up the second account, which only exists to hold the referring
    // transaction
    db.delete_account(other_account_id).await.unwrap();

    // Clean up the user, which is intentionally not deleted with the account
    let _ = db.delete_user(user_id).await;
}

#[tokio::test]
async fn sqlite_delete_account_with_transactions_and_filters() {
    let path = std::env::temp_dir().join("qualinvest_delete_account_test.db");
    let _ = std::fs::remove_file(&path);
    let db = finql::sqlite::SqliteDB::new(&format!("sqlite://{}", path.display()))
        .await
        .unwrap();
    db.clean().await.unwrap();
    db.clean_accounts().await.unwrap();
    db.clean_users().await.unwrap();
    db.clean_filters().await.unwrap();
    delete_account_with_data(&db, "test").await;
}

#[tokio::test]
#[ignore = "requires a PostgreSQL test database with initialized schema; set QUALINVEST_TEST_PG_URL"]
async fn postgres_delete_account_with_transactions_and_filters() {
    let url = std::env::var("QUALINVEST_TEST_PG_URL")
        .expect("environment variable QUALINVEST_TEST_PG_URL not set");
    let db = finql::postgres::PostgresDB::new(&url).await.unwrap();
    delete_account_with_data(&db, "qualinvest-test").await;
}
