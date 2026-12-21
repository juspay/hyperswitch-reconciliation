//! Lane plans loaded from rules created through the API.
//!
//! The grouping rules are unit-tested next to the lane model. These tests cover what
//! unit tests cannot: that the loader reads the account mappings the rule-creation API
//! writes, and that a plan never includes another profile's rules.

use common_enums::{BalanceDirection, StagingEntryProcessingMode};
use diesel_models::StorageResult;
use pretty_assertions::assert_eq;
use recon::domain::recon_engine::lanes::{load_lane_plans, ProfileLanePlan};
use storage_impl::Store;

use crate::{
    api::{
        account_test::create_test_account,
        recon_engine_test::types::{ReconRuleCustomConfig, ReconRuleEngine},
        recon_rule_test::create_test_recon_rule,
    },
    common::{TestApp, TestClient},
};

/// Creates a one-to-one rule.
pub async fn single_single_rule(
    client: &TestClient,
    token: &str,
    source_account_id: &str,
    target_account_id: &str,
) {
    create_test_recon_rule(
        client,
        token,
        ReconRuleEngine::OneToOneSingleSingleV1(("source".to_string(), "target".to_string())),
        Some("Lane rule".to_string()),
        Some("Lane rule description".to_string()),
        Some(1),
        ReconRuleCustomConfig::default(),
        vec![source_account_id.to_string()],
        vec![target_account_id.to_string()],
    )
    .await;
}

async fn load_profile_lane_plan(store: &Store, profile_id: &str) -> StorageResult<ProfileLanePlan> {
    let mut lane_plans = load_lane_plans(store, vec![profile_id.to_string()]).await?;

    Ok(lane_plans.remove(profile_id).unwrap_or_default())
}

#[tokio::test]
async fn plan_loaded_from_created_rules_groups_by_account_and_mode_within_one_profile() {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (_, profile_id, token) = client.bootstrap("lane-plan", "profile").await;
    let (_, other_profile_id, other_token) = client.bootstrap("lane-plan-other", "profile").await;

    let (a, b, c, d) = (
        create_test_account(&client, &token, "lane-a", BalanceDirection::Credit).await,
        create_test_account(&client, &token, "lane-b", BalanceDirection::Credit).await,
        create_test_account(&client, &token, "lane-c", BalanceDirection::Credit).await,
        create_test_account(&client, &token, "lane-d", BalanceDirection::Credit).await,
    );
    // r1 and r2 share source A. r3 uses B as a source, which r1 only uses as a target.
    single_single_rule(&client, &token, &a, &b).await;
    single_single_rule(&client, &token, &a, &c).await;
    single_single_rule(&client, &token, &b, &d).await;

    let other_source =
        create_test_account(&client, &other_token, "other-a", BalanceDirection::Credit).await;
    let other_target =
        create_test_account(&client, &other_token, "other-b", BalanceDirection::Credit).await;
    single_single_rule(&client, &other_token, &other_source, &other_target).await;

    let store = app.store().await;
    let plan = load_profile_lane_plan(&store, &profile_id)
        .await
        .expect("lane plan");

    let transaction = StagingEntryProcessingMode::Transaction;
    let confirmation = StagingEntryProcessingMode::Confirmation;

    assert_eq!(plan.lanes().len(), 2);

    let shared_source_lane = plan.lane_for(&a, transaction).expect("lane of A as source");
    assert_eq!(plan.lane_for(&b, confirmation), Some(shared_source_lane));
    assert_eq!(plan.lane_for(&c, confirmation), Some(shared_source_lane));

    let chained_lane = plan.lane_for(&b, transaction).expect("lane of B as source");
    assert_ne!(chained_lane, shared_source_lane);
    assert_eq!(plan.lane_for(&d, confirmation), Some(chained_lane));

    // Uncovered inputs and the other profile's accounts have no lane here.
    assert_eq!(plan.lane_for(&d, transaction), None);
    assert_eq!(plan.lane_for(&other_source, transaction), None);
    assert_eq!(plan.lane_for(&other_target, confirmation), None);

    let other_plan = load_profile_lane_plan(&store, &other_profile_id)
        .await
        .expect("other lane plan");
    assert_eq!(other_plan.lanes().len(), 1);
    assert_eq!(
        other_plan.lane_for(&other_source, transaction),
        other_plan.lane_for(&other_target, confirmation)
    );
    assert_eq!(other_plan.lane_for(&a, transaction), None);
}

#[tokio::test]
async fn profile_without_rules_has_an_empty_plan() {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (_, profile_id, token) = client.bootstrap("lane-plan-empty", "profile").await;
    let account_without_rules =
        create_test_account(&client, &token, "lane-unused", BalanceDirection::Credit).await;

    let store = app.store().await;
    let plan = load_profile_lane_plan(&store, &profile_id)
        .await
        .expect("lane plan");

    assert!(plan.lanes().is_empty());
    assert_eq!(
        plan.lane_for(
            &account_without_rules,
            StagingEntryProcessingMode::Transaction
        ),
        None
    );
}
