//! The background processor running against the test database.
//!
//! These tests run on their own (see `.config/nextest.toml`). Each one first lets the
//! processor finish whatever earlier tests left pending, so that everything pending
//! afterwards is the test's own.

use std::time::{Duration, Instant};

use common_enums::{BalanceDirection, DieselStagingEntryStatus, StagingEntryProcessingMode};
use common_utils::id_type::MerchantId;
use serde_json::json;
use storage_impl::Store;

use crate::{
    api::{
        account_test::create_test_account,
        lane_plan_test::single_single_rule,
        recon_processor_test::{create_pending_staging_entry, processor_status, update_processor},
    },
    common::{TestApp, TestClient},
};

const TEST_TIMEOUT: Duration = Duration::from_secs(60);

struct ProcessorTest {
    client: TestClient,
    store: Store,
    token: String,
    profile_id: String,
    merchant_id: MerchantId,
}

impl ProcessorTest {
    async fn start_with_nothing_pending(app: &TestApp, name: &str) -> Self {
        let client = app.api_client();
        let store = app.store().await;
        let (merchant_id, profile_id, token) = client.bootstrap(name, "profile").await;
        let test = Self {
            client,
            store,
            token,
            profile_id,
            merchant_id,
        };

        test.set_processor(json!({
            "status": "running",
            "processing_mode": "global",
            "idle_poll_interval_ms": 20,
            "discovery_interval_ms": 50,
            "min_discovery_gap_ms": 10,
        }))
        .await;
        test.wait_until("entries left by earlier tests are processed", || async {
            !test.anything_is_pending().await
        })
        .await;
        test.set_processor(json!({ "status": "stopped" })).await;

        test
    }

    async fn set_processor(&self, settings: serde_json::Value) {
        assert_eq!(update_processor(&self.client, settings).await, 200);
    }

    async fn create_account(&self, name: &str) -> String {
        create_test_account(&self.client, &self.token, name, BalanceDirection::Credit).await
    }

    async fn create_pending_entries(&self, account_id: &str, entry_count: usize) {
        for _ in 0..entry_count {
            create_pending_staging_entry(
                &self.client,
                &self.token,
                &self.profile_id,
                &self.merchant_id,
                account_id,
            )
            .await;
        }
    }

    async fn anything_is_pending(&self) -> bool {
        !self
            .store
            .list_all_staging_entries(Some(DieselStagingEntryStatus::Pending), 1)
            .await
            .expect("pending staging entries")
            .is_empty()
    }

    async fn pending_count(&self) -> i64 {
        self.store
            .count_pending_staging_entries_by_profile(&self.profile_id)
            .await
            .expect("pending count of the profile")
    }

    async fn account_has_pending_entries(&self, account_id: &str) -> bool {
        self.store
            .find_oldest_pending_staging_entry(account_id, StagingEntryProcessingMode::Transaction)
            .await
            .expect("oldest pending lookup")
            .is_some()
    }

    async fn wait_until<Condition, ConditionResult>(&self, description: &str, condition: Condition)
    where
        Condition: Fn() -> ConditionResult,
        ConditionResult: std::future::Future<Output = bool>,
    {
        let deadline = Instant::now() + TEST_TIMEOUT;
        while !condition().await {
            assert!(
                Instant::now() < deadline,
                "timed out waiting until {description}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

#[tokio::test]
async fn lanes_mode_processes_accounts_with_and_without_a_rule() {
    let app = TestApp::new().await;
    let test = ProcessorTest::start_with_nothing_pending(&app, "lanes-drain").await;
    let source_account = test.create_account("lanes-source").await;
    let target_account = test.create_account("lanes-target").await;
    let account_without_a_rule = test.create_account("lanes-no-rule").await;
    single_single_rule(&test.client, &test.token, &source_account, &target_account).await;
    test.create_pending_entries(&source_account, 3).await;
    test.create_pending_entries(&account_without_a_rule, 2)
        .await;
    assert_eq!(test.pending_count().await, 5);

    test.set_processor(json!({
        "status": "running",
        "processing_mode": "lanes",
        "max_active_lanes": 2,
    }))
    .await;

    test.wait_until("every entry is processed", || async {
        !test.anything_is_pending().await
    })
    .await;
}

#[tokio::test]
async fn stopping_in_lanes_mode_leaves_the_rest_pending_until_restarted() {
    let app = TestApp::new().await;
    let test = ProcessorTest::start_with_nothing_pending(&app, "lanes-stop").await;
    let first_account = test.create_account("stop-first").await;
    let second_account = test.create_account("stop-second").await;
    test.create_pending_entries(&first_account, 15).await;
    test.create_pending_entries(&second_account, 15).await;

    test.set_processor(json!({
        "status": "running",
        "processing_mode": "lanes",
        "max_active_lanes": 2,
    }))
    .await;
    test.wait_until("processing has started", || async {
        test.pending_count().await < 30
    })
    .await;
    test.set_processor(json!({ "status": "stopped" })).await;

    // An input that was in flight when the processor stopped is allowed to finish.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let pending_after_stopping = test.pending_count().await;
    assert!(pending_after_stopping > 0, "nothing was left to observe");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(test.pending_count().await, pending_after_stopping);

    test.set_processor(json!({ "status": "running" })).await;
    test.wait_until("every entry is processed", || async {
        !test.anything_is_pending().await
    })
    .await;
}

#[tokio::test]
async fn switching_from_lanes_to_global_mode_mid_run_loses_no_entry() {
    let app = TestApp::new().await;
    let test = ProcessorTest::start_with_nothing_pending(&app, "lanes-to-global").await;
    let first_account = test.create_account("switch-first").await;
    let second_account = test.create_account("switch-second").await;
    test.create_pending_entries(&first_account, 15).await;
    test.create_pending_entries(&second_account, 15).await;

    test.set_processor(json!({
        "status": "running",
        "processing_mode": "lanes",
        "max_active_lanes": 2,
    }))
    .await;
    test.wait_until("processing has started", || async {
        test.pending_count().await < 30
    })
    .await;
    test.set_processor(json!({ "processing_mode": "global" }))
        .await;

    test.wait_until("every entry is processed", || async {
        !test.anything_is_pending().await
    })
    .await;
}

#[tokio::test]
async fn a_lane_over_its_turn_budget_lets_a_waiting_lane_in() {
    let app = TestApp::new().await;
    let test = ProcessorTest::start_with_nothing_pending(&app, "lanes-budget").await;
    let busy_account = test.create_account("budget-busy").await;
    let small_account = test.create_account("budget-small").await;
    test.create_pending_entries(&busy_account, 60).await;

    test.set_processor(json!({
        "status": "running",
        "processing_mode": "lanes",
        "max_active_lanes": 1,
        "lane_turn_budget_ms": 30,
    }))
    .await;
    test.wait_until("the busy lane has started", || async {
        test.pending_count().await < 60
    })
    .await;
    test.create_pending_entries(&small_account, 1).await;

    test.wait_until("the small lane is processed", || async {
        !test.account_has_pending_entries(&small_account).await
    })
    .await;
    assert!(
        test.account_has_pending_entries(&busy_account).await,
        "the small lane only got its turn after the busy lane had finished"
    );

    test.wait_until("every entry is processed", || async {
        !test.anything_is_pending().await
    })
    .await;
}

#[tokio::test]
async fn a_rule_created_while_lanes_run_does_not_strand_any_entry() {
    let app = TestApp::new().await;
    let test = ProcessorTest::start_with_nothing_pending(&app, "lanes-rule-change").await;
    let source_account = test.create_account("rule-change-source").await;
    let first_target = test.create_account("rule-change-first-target").await;
    let second_target = test.create_account("rule-change-second-target").await;
    single_single_rule(&test.client, &test.token, &source_account, &first_target).await;
    test.create_pending_entries(&source_account, 20).await;
    test.create_pending_entries(&second_target, 20).await;

    test.set_processor(json!({
        "status": "running",
        "processing_mode": "lanes",
        "max_active_lanes": 2,
    }))
    .await;
    test.wait_until("processing has started", || async {
        test.pending_count().await < 40
    })
    .await;

    // Joins the two lanes that are being worked into one.
    single_single_rule(&test.client, &test.token, &source_account, &second_target).await;
    test.create_pending_entries(&source_account, 5).await;
    test.create_pending_entries(&second_target, 5).await;

    test.wait_until("every entry is processed", || async {
        !test.anything_is_pending().await
    })
    .await;
}

#[tokio::test]
async fn processor_status_shows_the_lanes_being_worked() {
    let app = TestApp::new().await;
    let test = ProcessorTest::start_with_nothing_pending(&app, "lanes-activity").await;
    let busy_account = test.create_account("activity-busy").await;
    test.create_pending_entries(&busy_account, 40).await;

    test.set_processor(json!({
        "status": "running",
        "processing_mode": "lanes",
        "max_active_lanes": 1,
    }))
    .await;
    test.wait_until("the status shows a lane being worked", || async {
        !processor_status(&test.client)
            .await
            .activity
            .lanes_being_worked
            .is_empty()
    })
    .await;

    let activity = processor_status(&test.client).await.activity;
    if let Some(lane_being_worked) = activity.lanes_being_worked.first() {
        assert!(lane_being_worked
            .keys
            .iter()
            .any(|key| key.account_id == busy_account));
    }
    assert!(activity.last_discovery_at.is_some());

    test.wait_until("every entry is processed", || async {
        !test.anything_is_pending().await
    })
    .await;
    test.set_processor(json!({ "status": "stopped" })).await;
    test.wait_until("the status shows no lane being worked", || async {
        processor_status(&test.client)
            .await
            .activity
            .lanes_being_worked
            .is_empty()
    })
    .await;
}
