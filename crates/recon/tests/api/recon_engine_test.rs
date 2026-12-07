use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap};

use masking::ExposeInterface;

use api_models::{
    entry::GetEntryResponse,
    recon_engine::ReconTriggerResponse,
    search_expectation::SearchExpectationResponse,
    search_group::SearchGroupResponse,
    staging_entry::{ApiStagingEntryStatus, GetStagingEntryResponse, StagingEntryCreateRequestV2},
    GetAccountResponse,
};
use common_enums::{EntryStatus, SearchGroupStatus, StagingEntryProcessingMode};
use common_types::amount::AmountType;
use rstest::rstest;

use crate::{
    api::{
        recon_engine_test::types::{
            ExpectedAccountBalances, ReconRuleCustomConfig, ReconRuleEngine, ReconRuleEngineExt,
            ReconTestEntry, ReconTestOutcome,
        },
        recon_rule_test::create_test_recon_rule,
        transformation_test::create_transformation_config,
    },
    common::{TestApp, TestClient},
};

pub mod balance_baseline;
pub mod one_to_many_test;
pub mod one_to_one_test;
pub mod types;

#[rstest]
#[case("process")]
#[case("process_duplicate")]
#[actix_web::test]
async fn staging_entry_processing_requires_admin_key(#[case] operation: &str) {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (_, _, token) = client.bootstrap("Test Merchant", "Test Profile").await;
    let path = format!("/recon_engine/stag_ent_missing/{operation}");

    let response = client.post(&path).send().await;
    assert_eq!(response.status(), 401);

    let response = client.post(&path).with_auth(&token).send().await;
    assert_eq!(response.status(), 401);

    let response = client
        .post(&path)
        .header("Authorization", "admin-api-key=invalid")
        .send()
        .await;
    assert_eq!(response.status(), 401);

    // A valid admin key reaches the lookup without a JWT or profile header.
    let response = client.post(&path).with_admin_key().send().await;
    assert_eq!(response.status(), 404);
}

pub async fn run_recon_engine_test(
    rule_type: ReconRuleEngine,
    rule_custom_config: ReconRuleCustomConfig,
    test_entries: Vec<ReconTestEntry>,
) {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("Test Merchant", "Test Profile").await;

    let (source_accounts, target_accounts) = rule_type.create_accounts(&client, &token).await;

    let _recon_rule = create_test_recon_rule(
        &client,
        &token,
        rule_type,
        Some("Test Rule".to_string()),
        Some("Test description".to_string()),
        Some(1),
        rule_custom_config.populate_account_ids(
            source_accounts
                .iter()
                .chain(target_accounts.iter())
                .map(|a| (a.account_name.clone(), a.account_id.clone()))
                .collect(),
        ),
        source_accounts
            .iter()
            .map(|acc| acc.account_id.clone())
            .collect(),
        target_accounts
            .iter()
            .map(|acc| acc.account_id.clone())
            .collect(),
    )
    .await;

    let account_name_to_id: HashMap<String, String> = source_accounts
        .iter()
        .chain(target_accounts.iter())
        .map(|acc| (acc.account_name.clone(), acc.account_id.clone()))
        .collect();

    let all_metadata_fields: Vec<_> = test_entries
        .iter()
        .flat_map(|e| e.staging_entry_data.get_metadata_fields())
        .collect();

    // Create Transformations for source accounts
    let mut transformations_map = HashMap::new();
    for account in source_accounts.iter() {
        let transformation_config = create_transformation_config(
            &profile_id,
            &account.account_id,
            None,
            &merchant_id,
            &token,
            &client,
            "metadata.transaction_id".parse().unwrap(),
            StagingEntryProcessingMode::Transaction,
            all_metadata_fields.clone(),
        )
        .await;
        transformations_map.insert(account.account_id.clone(), transformation_config);
    }

    // Create Transformations for target accounts
    for account in target_accounts.iter() {
        let transformation_config = create_transformation_config(
            &profile_id,
            &account.account_id,
            None,
            &merchant_id,
            &token,
            &client,
            "metadata.transaction_id".parse().unwrap(),
            StagingEntryProcessingMode::Confirmation,
            all_metadata_fields.clone(),
        )
        .await;
        transformations_map.insert(account.account_id.clone(), transformation_config);
    }

    let mut processed_transaction_ids = BTreeSet::new();

    // Create Staging Entries
    for entry in test_entries.iter() {
        let account_id = match entry.staging_entry_data.processing_mode {
            StagingEntryProcessingMode::Transaction => {
                &source_accounts
                    .iter()
                    .find(|acc| acc.account_name == entry.account_name)
                    .unwrap()
                    .account_id
            }
            StagingEntryProcessingMode::Confirmation => {
                &target_accounts
                    .iter()
                    .find(|acc| acc.account_name == entry.account_name)
                    .unwrap()
                    .account_id
            }
        };
        let transformation_config = transformations_map.get(account_id).unwrap();
        let staging_entry_create_request = StagingEntryCreateRequestV2 {
            account_id: account_id.clone(),
            transformation_id: transformation_config.transformation_id.clone(),
            metadata_schema_id: transformation_config.metadata_schema_id.clone(),
            raw_data: entry.staging_entry_data.get_raw_data(),
            transformation_history_id: None,
        };
        let create_response = client
            .post("/staging_entries/v2")
            .with_auth(&token)
            .json(&staging_entry_create_request)
            .send()
            .await;
        if create_response.status() != 201 {
            panic!(
                "staging entry creation failed: {:?}",
                create_response.text().await
            );
        }
        assert_eq!(create_response.status(), 201);
        let created_staging_entry: GetStagingEntryResponse =
            client.expect_success(create_response).await;

        // A rejected step must preserve the exact active search rows, not merely
        // the account totals. The preceding success fixture asserts their count/key.
        let expectations_before_failure =
            if matches!(&entry.expected_result, ReconTestOutcome::Failure { .. }) {
                Some(
                    snapshot_search_expectations(&client, &token, &processed_transaction_ids).await,
                )
            } else {
                None
            };

        let process_response = client
            .post(&format!(
                "/recon_engine/{id}/process",
                id = created_staging_entry.id
            ))
            .with_admin_key()
            .send()
            .await;
        assert_eq!(process_response.status(), 200);
        let processed_staging_entry: ReconTriggerResponse =
            client.expect_success(process_response).await;

        let (transaction, expected_result) = match (processed_staging_entry, &entry.expected_result)
        {
            (ReconTriggerResponse::Success(transaction), ReconTestOutcome::Success(expected)) => {
                (*transaction, expected)
            }
            (
                ReconTriggerResponse::Failure(message),
                ReconTestOutcome::Failure {
                    reason,
                    account_balances,
                },
            ) => {
                let response = client
                    .get("/staging_entries")
                    .with_auth(&token)
                    .send()
                    .await;
                assert_eq!(response.status(), 200, "Engine failure: {message}");
                let versions: Vec<GetStagingEntryResponse> = client.expect_success(response).await;
                let current = versions
                    .into_iter()
                    .filter(|version| {
                        version.staging_entry_id == created_staging_entry.staging_entry_id
                    })
                    .max_by_key(|version| version.version)
                    .unwrap_or_else(|| {
                        panic!(
                            "Failed staging entry must remain visible; engine failure: {message}"
                        )
                    });
                assert_eq!(
                    current.status,
                    ApiStagingEntryStatus::NeedsManualReview(Some(*reason)),
                    "Unexpected failure reason; engine failure: {message}"
                );
                assert_eq!(
                    current.version,
                    created_staging_entry.version + 1,
                    "Engine failure: {message}"
                );
                let expectations_after_failure =
                    snapshot_search_expectations(&client, &token, &processed_transaction_ids).await;
                assert_eq!(
                    expectations_after_failure,
                    expectations_before_failure
                        .expect("Expected failure must have a pre-processing snapshot"),
                    "Failed step changed active search expectations; engine failure: {message}"
                );
                assert_account_balances(
                    &client,
                    &token,
                    &account_name_to_id,
                    account_balances,
                    &created_staging_entry,
                )
                .await;
                continue;
            }
            (actual, expected) => {
                panic!("Unexpected processing outcome: {actual:?}; expected {expected:?}")
            }
        };

        processed_transaction_ids.insert(transaction.id.clone());

        let entries_response = client
            .get(&format!(
                "/transactions/{transaction_id}/entries",
                transaction_id = transaction.transaction_id
            ))
            .with_auth(&token)
            .send()
            .await;
        assert_eq!(entries_response.status(), 200);
        let entries: Vec<GetEntryResponse> = client.expect_success(entries_response).await;
        let latest_entries = entries
            .into_iter()
            .filter(|entry| entry.status != EntryStatus::Archived)
            .collect::<Vec<GetEntryResponse>>();

        let staging_entries_list = client
            .get("/staging_entries")
            .with_auth(&token)
            .send()
            .await;
        assert_eq!(staging_entries_list.status(), 200);
        let staging_entries: Vec<GetStagingEntryResponse> =
            client.expect_success(staging_entries_list).await;

        let current_staging_entry = staging_entries
            .into_iter()
            .filter(|entry| entry.staging_entry_id == created_staging_entry.staging_entry_id)
            .max_by_key(|entry| entry.version)
            .unwrap();

        // Assertions
        assert_eq!(
            current_staging_entry.status,
            expected_result.expected_staging_entry_status
        );

        assert_eq!(
            transaction.status,
            expected_result.expected_transaction_status
        );
        if let Some(expected_version) = expected_result.expected_transaction_version {
            assert_eq!(transaction.version, expected_version);
        }
        if let Some((expected_credit, expected_debit)) =
            expected_result.expected_transaction_amounts
        {
            assert_eq!(transaction.credit_amount.value, expected_credit);
            assert_eq!(transaction.debit_amount.value, expected_debit);
        }
        assert_eq!(
            latest_entries.len(),
            expected_result.expected_entries_data.len()
        );
        // Consume each match once: identical expected entries must correspond to
        // distinct actual entries, rather than repeatedly matching the same row.
        let mut unmatched_entries: Vec<_> = latest_entries.iter().collect();
        for expected_entry in &expected_result.expected_entries_data {
            let position = unmatched_entries.iter().position(|entry| {
                entry.status == expected_entry.status
                    && entry.amount.value == expected_entry.amount
                    && entry.entry_type == expected_entry.entry_type
            });
            let position = position.unwrap_or_else(|| {
                panic!(
                    "Entry missing or wrong multiplicity. Expected: {expected_entry:#?}\nActual: {latest_entries:#?}"
                )
            });
            unmatched_entries.swap_remove(position);
        }
        assert!(unmatched_entries.is_empty());

        if let Some(expected_balances) = &expected_result.expected_account_balances {
            assert_account_balances(
                &client,
                &token,
                &account_name_to_id,
                expected_balances,
                &created_staging_entry,
            )
            .await;
        }

        if let Some(expected_search_group_status) = expected_result.expected_search_group_status {
            let search_group_response = client
                .get(&format!(
                    "/search_groups/primary_transaction/{}",
                    transaction.id
                ))
                .with_auth(&token)
                .send()
                .await;

            match expected_search_group_status {
                SearchGroupStatus::Active => {
                    assert_eq!(
                        search_group_response.status(),
                        200,
                        "Expected search group to exist for transaction {}",
                        transaction.id
                    );
                    let search_group: SearchGroupResponse =
                        client.expect_success(search_group_response).await;

                    // Both search-group read routes should return the same profile-scoped group.
                    let response = client
                        .get(&format!("/search_groups/{}", search_group.id))
                        .with_auth(&token)
                        .send()
                        .await;
                    let search_group_by_id: SearchGroupResponse =
                        client.expect_success(response).await;
                    assert_eq!(search_group_by_id.id, search_group.id);
                    assert_eq!(search_group_by_id.profile_id, search_group.profile_id);
                    assert_eq!(
                        search_group_by_id.primary_transaction_id,
                        search_group.primary_transaction_id
                    );
                    assert_eq!(
                        search_group.status,
                        SearchGroupStatus::Active,
                        "Search group status mismatch for transaction {}",
                        transaction.id
                    );
                }
                SearchGroupStatus::Archived => {
                    assert_eq!(
                        search_group_response.status(),
                        404,
                        "Expected no active search group to exist for transaction {}",
                        transaction.id
                    );
                }
            }
        }

        if let Some(expected_expectations) = expected_result.expected_search_expectations.as_ref() {
            let response = client
                .get(&format!(
                    "/search_expectations/primary_transaction/{}",
                    transaction.id
                ))
                .with_auth(&token)
                .send()
                .await;

            assert_eq!(
                response.status(),
                200,
                "Unexpected status from search_expectations endpoint for transaction {}",
                transaction.id
            );

            let actual: Vec<(String, String)> = client
                .expect_success::<Vec<SearchExpectationResponse>>(response)
                .await
                .into_iter()
                .map(|se| (se.target_account_id, se.hashed_source_value.expose()))
                .collect::<BinaryHeap<_>>()
                .into_sorted_vec();

            let expected: Vec<(String, String)> = expected_expectations
                .iter()
                .map(|exp| {
                    let account_id = account_name_to_id
                        .get(&exp.account_name)
                        .unwrap_or_else(|| {
                            panic!("Test fixture error: expected account not found in created accounts")
                        })
                        .clone();
                    let hashed = recon::utils::recon_engine::hash_string(&exp.source_value).expose();
                    (account_id, hashed)
                })
                .collect::<BinaryHeap<_>>()
                .into_sorted_vec();

            assert_eq!(
                actual, expected,
                "Search expectations mismatch for transaction {}",
                transaction.id
            );
        }
    }
}

// Key by physical row ID so deletion/recreation, duplication, and field changes
// are detected independently of response ordering.
async fn snapshot_search_expectations(
    client: &TestClient,
    token: &str,
    primary_transaction_ids: &BTreeSet<String>,
) -> BTreeMap<String, serde_json::Value> {
    let mut snapshot = BTreeMap::new();
    for primary_transaction_id in primary_transaction_ids {
        let response = client
            .get(&format!(
                "/search_expectations/primary_transaction/{primary_transaction_id}"
            ))
            .with_auth(token)
            .send()
            .await;
        assert_eq!(response.status(), 200);
        let expectations: Vec<SearchExpectationResponse> = client.expect_success(response).await;
        for expectation in expectations {
            snapshot.insert(
                expectation.id.clone(),
                serde_json::to_value(&expectation).expect("Search expectation must serialize"),
            );
        }
    }
    snapshot
}

async fn assert_account_balances(
    client: &TestClient,
    token: &str,
    account_name_to_id: &HashMap<String, String>,
    expected_balances: &[ExpectedAccountBalances],
    staging_entry: &GetStagingEntryResponse,
) {
    for (position, expected) in expected_balances.iter().enumerate() {
        let account_id = account_name_to_id
            .get(&expected.account_name)
            .unwrap_or_else(|| {
                panic!("Expected balance #{position} names an account the fixture did not create")
            });
        let response = client
            .get(&format!("/accounts/{account_id}"))
            .with_auth(token)
            .send()
            .await;
        assert_eq!(response.status(), 200);
        let account: GetAccountResponse = client.expect_success(response).await;
        let components = [
            ("pending_debits", account.pending_debits, expected.pending.0),
            (
                "pending_credits",
                account.pending_credits,
                expected.pending.1,
            ),
            (
                "expected_debits",
                account.expected_debits,
                expected.expected.0,
            ),
            (
                "expected_credits",
                account.expected_credits,
                expected.expected.1,
            ),
            ("matched_debits", account.matched_debits, expected.matched.0),
            (
                "matched_credits",
                account.matched_credits,
                expected.matched.1,
            ),
            (
                "mismatched_debits",
                account.mismatched_debits,
                expected.mismatched.0,
            ),
            (
                "mismatched_credits",
                account.mismatched_credits,
                expected.mismatched.1,
            ),
            ("posted_debits", account.posted_debits, expected.posted.0),
            ("posted_credits", account.posted_credits, expected.posted.1),
        ];
        for (component, actual, expected_value) in components {
            assert_eq!(actual.currency, staging_entry.amount.currency);
            let actual_value = AmountType::from_major_unit(actual.value, actual.currency)
                .expect("Account component must be a valid monetary amount")
                .value()
                .get_amount_as_i64();
            assert_eq!(
                actual_value, expected_value,
                "Expected balance #{position}, component {component}, after staging entry {}",
                staging_entry.id
            );
        }
    }
}
