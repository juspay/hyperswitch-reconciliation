//! The background processor's runtime settings and the queries lane processing runs.
//!
//! No test here sets the processor to running: every test process shares one database,
//! so a running processor would consume other tests' pending entries. Tests that run
//! the processor live in `background_processor_test`, which runs on its own.

use api_models::recon_engine::ProcessorStatusResponse;
use common_enums::{
    BalanceDirection, ReconProcessingMode, ReconProcessorStatus, StagingEntryProcessingMode,
};
use common_types::staging_entry::{
    PendingData, PendingDataV1, StagingEntryData, StagingEntryDataV2,
};
use common_utils::id_type::MerchantId;
use pretty_assertions::assert_eq;
use serde_json::json;

use crate::{
    api::{account_test::create_test_account, staging_entry_test::create_test_staging_entry},
    common::{TestApp, TestClient},
};

const PROCESSOR_STATUS_PATH: &str = "/recon_engine/processor/status";

pub async fn processor_status(client: &TestClient) -> ProcessorStatusResponse {
    let response = client
        .get(PROCESSOR_STATUS_PATH)
        .with_admin_key()
        .send()
        .await;
    client.expect_success(response).await
}

pub async fn update_processor(client: &TestClient, request: serde_json::Value) -> u16 {
    client
        .post(PROCESSOR_STATUS_PATH)
        .with_admin_key()
        .json(&request)
        .send()
        .await
        .status()
        .as_u16()
}

/// Creates a pending Transaction-mode staging entry and returns its primary ID.
pub async fn create_pending_staging_entry(
    client: &TestClient,
    token: &str,
    profile_id: &str,
    merchant_id: &MerchantId,
    account_id: &str,
) -> String {
    create_test_staging_entry(
        client,
        token,
        profile_id,
        account_id,
        merchant_id,
        StagingEntryData::V2(StagingEntryDataV2::Pending(PendingData::V1(
            PendingDataV1::New,
        ))),
        String::new(),
    )
    .await
    .id
}

#[tokio::test]
async fn processor_starts_stopped_in_global_mode_with_one_lane() {
    let app = TestApp::new().await;
    let client = app.api_client();

    let status = processor_status(&client).await;

    assert_eq!(status.status, ReconProcessorStatus::Stopped);
    assert_eq!(status.processing_mode, ReconProcessingMode::Global);
    assert_eq!(status.max_active_lanes, 1);
    assert_eq!(status.idle_poll_interval_ms, 5000);
    assert_eq!(status.discovery_interval_ms, 5000);
    assert_eq!(status.min_discovery_gap_ms, 1000);
    assert_eq!(status.lane_turn_budget_ms, 5000);
    assert!(status.activity.lanes_being_worked.is_empty());
    assert_eq!(status.activity.lanes_waiting, 0);
    assert_eq!(status.activity.last_discovery_at, None);
}

#[tokio::test]
async fn processor_timings_are_changed_one_at_a_time_and_cannot_be_zero() {
    let app = TestApp::new().await;
    let client = app.api_client();

    assert_eq!(
        update_processor(
            &client,
            json!({ "lane_turn_budget_ms": 250, "discovery_interval_ms": 100 })
        )
        .await,
        200
    );
    let status = processor_status(&client).await;
    assert_eq!(status.lane_turn_budget_ms, 250);
    assert_eq!(status.discovery_interval_ms, 100);
    assert_eq!(status.min_discovery_gap_ms, 1000);
    assert_eq!(status.idle_poll_interval_ms, 5000);

    assert_eq!(
        update_processor(&client, json!({ "idle_poll_interval_ms": 0 })).await,
        400
    );
    assert_eq!(processor_status(&client).await.idle_poll_interval_ms, 5000);
}

#[tokio::test]
async fn processor_settings_change_only_the_fields_that_are_sent() {
    let app = TestApp::new().await;
    let client = app.api_client();

    assert_eq!(
        update_processor(
            &client,
            json!({ "processing_mode": "lanes", "max_active_lanes": 4 })
        )
        .await,
        200
    );
    let status = processor_status(&client).await;
    assert_eq!(status.processing_mode, ReconProcessingMode::Lanes);
    assert_eq!(status.max_active_lanes, 4);
    assert_eq!(status.status, ReconProcessorStatus::Stopped);

    assert_eq!(
        update_processor(&client, json!({ "processing_mode": "global" })).await,
        200
    );
    let status = processor_status(&client).await;
    assert_eq!(status.processing_mode, ReconProcessingMode::Global);
    assert_eq!(status.max_active_lanes, 4);

    assert_eq!(
        update_processor(&client, json!({ "status": "stopped" })).await,
        200
    );
    assert_eq!(processor_status(&client).await.max_active_lanes, 4);
}

#[tokio::test]
async fn processor_rejects_out_of_range_limits_unknown_modes_and_unknown_fields() {
    let app = TestApp::new().await;
    let client = app.api_client();

    assert_eq!(
        update_processor(&client, json!({ "max_active_lanes": 0 })).await,
        400
    );
    assert_eq!(
        update_processor(&client, json!({ "processing_mode": "parallel" })).await,
        400
    );
    assert_eq!(
        update_processor(&client, json!({ "max_active_lanes": 65 })).await,
        400
    );
    assert_eq!(
        update_processor(&client, json!({ "max_active_lane": 3 })).await,
        400
    );

    let status = processor_status(&client).await;
    assert_eq!(status.processing_mode, ReconProcessingMode::Global);
    assert_eq!(status.max_active_lanes, 1);
}

#[tokio::test]
async fn oldest_pending_entry_is_per_account_and_processing_mode_and_skips_processed_ones() {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("oldest-pending", "profile").await;
    let account_id =
        create_test_account(&client, &token, "oldest-pending", BalanceDirection::Credit).await;
    let first_entry_id =
        create_pending_staging_entry(&client, &token, &profile_id, &merchant_id, &account_id).await;
    let second_entry_id =
        create_pending_staging_entry(&client, &token, &profile_id, &merchant_id, &account_id).await;
    let store = app.store().await;

    let oldest_pending_id = |processing_mode| {
        let (store, account_id) = (store.clone(), account_id.clone());
        async move {
            store
                .find_oldest_pending_staging_entry(&account_id, processing_mode)
                .await
                .expect("oldest pending lookup")
                .map(|staging_entry| staging_entry.id)
        }
    };

    assert_eq!(
        oldest_pending_id(StagingEntryProcessingMode::Transaction).await,
        Some(first_entry_id.clone())
    );
    assert_eq!(
        oldest_pending_id(StagingEntryProcessingMode::Confirmation).await,
        None
    );

    // No rule covers the account, so processing moves the first entry out of pending.
    let process_response = client
        .post(&format!("/recon_engine/{first_entry_id}/process"))
        .with_admin_key()
        .send()
        .await;
    assert_eq!(process_response.status(), 200);

    assert_eq!(
        oldest_pending_id(StagingEntryProcessingMode::Transaction).await,
        Some(second_entry_id)
    );
}

#[tokio::test]
async fn each_account_and_mode_with_pending_entries_is_listed_exactly_once() {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("pending-accounts", "profile").await;
    let (busy_account, other_busy_account, idle_account) = (
        create_test_account(&client, &token, "pending-busy", BalanceDirection::Credit).await,
        create_test_account(&client, &token, "pending-other", BalanceDirection::Credit).await,
        create_test_account(&client, &token, "pending-idle", BalanceDirection::Credit).await,
    );
    for account_id in [&busy_account, &busy_account, &other_busy_account] {
        create_pending_staging_entry(&client, &token, &profile_id, &merchant_id, account_id).await;
    }

    let pending_keys = app
        .store()
        .await
        .list_pending_staging_entry_keys()
        .await
        .expect("pending staging entry keys");

    let distinct_keys: std::collections::HashSet<(&str, StagingEntryProcessingMode)> = pending_keys
        .iter()
        .map(|key| (key.account_id.as_str(), key.processing_mode))
        .collect();
    assert_eq!(pending_keys.len(), distinct_keys.len());

    let modes_and_profile_of = |account_id: &str| -> Vec<(StagingEntryProcessingMode, &str)> {
        pending_keys
            .iter()
            .filter(|key| key.account_id == account_id)
            .map(|key| (key.processing_mode, key.profile_id.as_str()))
            .collect()
    };
    let only_transactions_of_this_profile =
        vec![(StagingEntryProcessingMode::Transaction, profile_id.as_str())];
    assert_eq!(
        modes_and_profile_of(&busy_account),
        only_transactions_of_this_profile
    );
    assert_eq!(
        modes_and_profile_of(&other_busy_account),
        only_transactions_of_this_profile
    );
    assert_eq!(modes_and_profile_of(&idle_account), vec![]);
}
