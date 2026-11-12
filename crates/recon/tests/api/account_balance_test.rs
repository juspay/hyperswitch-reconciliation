//! Direct-database checks for aggregated account balance persistence.
//!
//! The reconciliation engine registers entry balance effects in an
//! `AccountBalanceAccumulator` and flushes them once per commit. These tests drive the
//! flush directly against the test database, which the HTTP API cannot do, to prove
//! that the additive update lands and that a failed flush leaves no partial change.

use api_models::account::GetAccountResponse;
use async_bb8_diesel::{AsyncConnection, ConnectionManager};
use bb8::Pool;
use common_enums::{BalanceDirection, EntryStatus};
use common_types::units::{FloatMajorUnit, MinorUnit};
use diesel::PgConnection;
use diesel_models::{errors::DatabaseError, query::account_balance::AccountBalanceAccumulator};
use pretty_assertions::assert_eq;
use storage_impl::Store;

use crate::{
    api::account_test::create_test_account,
    common::{TestApp, TestClient},
};

/// Sorts after every generated `account_…` ID, so an ordered flush updates the real
/// account first and only then fails on this one.
const MISSING_ACCOUNT_ID: &str = "zzz_missing_account";

/// Sorts before every generated `account_…` ID.
const MISSING_ACCOUNT_ID_FIRST: &str = "aaa_missing_account";

async fn balance_components(
    client: &TestClient,
    token: &str,
    account_id: &str,
) -> Vec<(&'static str, FloatMajorUnit)> {
    let response = client
        .get(&format!("/accounts/{account_id}"))
        .with_auth(token)
        .send()
        .await;
    let account: GetAccountResponse = client.expect_success(response).await;
    vec![
        ("pending_debits", account.pending_debits.value),
        ("pending_credits", account.pending_credits.value),
        ("expected_debits", account.expected_debits.value),
        ("expected_credits", account.expected_credits.value),
        ("matched_debits", account.matched_debits.value),
        ("matched_credits", account.matched_credits.value),
        ("mismatched_debits", account.mismatched_debits.value),
        ("mismatched_credits", account.mismatched_credits.value),
        ("posted_debits", account.posted_debits.value),
        ("posted_credits", account.posted_credits.value),
    ]
}

async fn store_for(app: &TestApp) -> Store {
    let manager =
        ConnectionManager::<PgConnection>::new(app.config.database.get_inner().get_database_url());
    let master_pool = Pool::builder()
        .build(manager)
        .await
        .expect("test database pool");
    Store { master_pool }
}

#[tokio::test]
async fn flush_applies_net_delta_additively_in_one_update() {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (_, _, token) = client.bootstrap("balance-flush-net", "profile").await;
    let account_id =
        create_test_account(&client, &token, "net-delta", BalanceDirection::Credit).await;
    let before = balance_components(&client, &token, &account_id).await;

    let store = store_for(&app).await;
    let conn = store.get_connection().await.expect("connection");
    let flushed_account_id = account_id.clone();
    conn.transaction_async(|conn| async move {
        let mut balances = AccountBalanceAccumulator::new();
        // 123.45 pending credit applied, 23.45 of it reversed: net +100.00 pending credits.
        balances
            .apply_entry(
                &flushed_account_id,
                BalanceDirection::Credit,
                EntryStatus::Pending,
                MinorUnit::new(12_345),
            )
            .map_err(|e| *e.current_context())?;
        balances
            .reverse_entry(
                &flushed_account_id,
                BalanceDirection::Credit,
                EntryStatus::Pending,
                MinorUnit::new(2_345),
            )
            .map_err(|e| *e.current_context())?;
        balances
            .flush(&conn)
            .await
            .map_err(|e| *e.current_context())
    })
    .await
    .expect("flush must succeed");

    let after = balance_components(&client, &token, &account_id).await;
    let expected: Vec<(&str, FloatMajorUnit)> = before
        .iter()
        .map(|(component, value)| {
            let value = if *component == "pending_credits" {
                FloatMajorUnit::new(value.0 + 100.0)
            } else {
                *value
            };
            (*component, value)
        })
        .collect();
    assert_eq!(after, expected);
}

#[tokio::test]
async fn flush_rolls_back_the_whole_transaction_when_an_account_is_missing() {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (_, _, token) = client.bootstrap("balance-flush-rollback", "profile").await;
    let account_id =
        create_test_account(&client, &token, "rollback", BalanceDirection::Credit).await;
    let before = balance_components(&client, &token, &account_id).await;

    let store = store_for(&app).await;
    let conn = store.get_connection().await.expect("connection");
    let flushed_account_id = account_id.clone();
    let result: Result<(), DatabaseError> = conn
        .transaction_async(|conn| async move {
            let mut balances = AccountBalanceAccumulator::new();
            balances
                .apply_entry(
                    &flushed_account_id,
                    BalanceDirection::Credit,
                    EntryStatus::Pending,
                    MinorUnit::new(12_345),
                )
                .map_err(|e| *e.current_context())?;
            balances
                .apply_entry(
                    MISSING_ACCOUNT_ID,
                    BalanceDirection::Credit,
                    EntryStatus::Pending,
                    MinorUnit::new(1),
                )
                .map_err(|e| *e.current_context())?;
            balances
                .flush(&conn)
                .await
                .map_err(|e| *e.current_context())
        })
        .await;

    assert!(
        matches!(result, Err(DatabaseError::NotFound)),
        "flush must fail the transaction on a missing account, got {result:?}"
    );

    let after = balance_components(&client, &token, &account_id).await;
    assert_eq!(
        after, before,
        "the real account was updated before the missing one and must have rolled back"
    );
}

#[tokio::test]
async fn flush_updates_every_touched_account_even_when_its_net_delta_is_zero() {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (_, _, token) = client.bootstrap("balance-flush-zero", "profile").await;
    let account_id =
        create_test_account(&client, &token, "net-zero", BalanceDirection::Credit).await;
    let before = balance_components(&client, &token, &account_id).await;

    let store = store_for(&app).await;
    let conn = store.get_connection().await.expect("connection");
    let flushed_account_id = account_id.clone();
    let result: Result<(), DatabaseError> = conn
        .transaction_async(|conn| async move {
            let mut balances = AccountBalanceAccumulator::new();
            // Net zero on a missing account is still an update, so it must still fail.
            balances
                .apply_entry(
                    MISSING_ACCOUNT_ID_FIRST,
                    BalanceDirection::Debit,
                    EntryStatus::Posted,
                    MinorUnit::new(7),
                )
                .map_err(|e| *e.current_context())?;
            balances
                .reverse_entry(
                    MISSING_ACCOUNT_ID_FIRST,
                    BalanceDirection::Debit,
                    EntryStatus::Posted,
                    MinorUnit::new(7),
                )
                .map_err(|e| *e.current_context())?;
            balances
                .apply_entry(
                    &flushed_account_id,
                    BalanceDirection::Credit,
                    EntryStatus::Pending,
                    MinorUnit::new(100),
                )
                .map_err(|e| *e.current_context())?;
            balances
                .flush(&conn)
                .await
                .map_err(|e| *e.current_context())
        })
        .await;

    assert!(
        matches!(result, Err(DatabaseError::NotFound)),
        "a net-zero delta on a missing account must still fail the flush, got {result:?}"
    );
    let after = balance_components(&client, &token, &account_id).await;
    assert_eq!(after, before);
}
