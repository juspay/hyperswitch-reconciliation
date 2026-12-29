use std::collections::HashMap;

use api_models::{
    bulk_operations::{
        BulkOperationResultItem, BulkResultStatus, FlowBulkAction, FlowBulkOperationRequest,
        FlowBulkSelection,
    },
    business_profile::{FlowStatusResponse, LinkingStatusResponse},
    entry::GetEntryResponse,
    entry_link::GetEntryLinkResponse,
    flow_config::{GetFlowConfigResponse, GetTransactionFlowResponse},
    flow_processor::{
        ApiEntryLinkFlowStatus, ApiListFlowEntryLinksFilters, FlowProcessorStatusResponse,
        FlowTriggerResponse, VoidFlowRequest,
    },
    transaction::{DirectTransactionEntry, TransactionEntry, TransactionRequest},
};
use common_enums::{BalanceDirection, Currency, FlowProcessorStatus, ProcessorMode};
use common_types::{
    flow::{
        status::{DomainEntryLinkFlowStatus, EntryLinkFlowFailureData},
        EntryLinkFlowData, EntryLinkFlowDataV1, FlowFailureData, FlowFailureDataV1,
        FlowProcessingErrorType, FlowProcessingErrorTypeV1,
    },
    units::FloatMajorUnit,
};
use masking::Secret;
use pretty_assertions::assert_eq;
use rstest::rstest;
use serde_json::{json, Value};

use crate::{
    api::{
        flow_config_test::{
            assert_error_message, create_flow_config, flow_config_request, setup_flows,
            update_flow_config, FlowSetup,
        },
        linking_processor::{assert_api_error, create_entries, linked_entries, process_success},
    },
    common::{TestApp, TestClient},
};

type Edge = (&'static str, &'static str);

const NO_FLOW_CONFIG_FOUND: &str = "No flow config found for processing";

/// Transactions named after their rule: `p*` payments (the anchor rule), `s*` settlements,
/// `b*` bank transfers and `l*` ledger postings. Every edge gets its own matching value, so it links one confirmation
/// entry of its upstream transaction to one transaction entry of its downstream transaction.
struct FlowGraph<'a> {
    client: &'a TestClient,
    token: &'a str,
    setup: &'a FlowSetup,
    edges: &'a [Edge],
    transaction_ids: HashMap<&'static str, String>,
    confirmation_entry_ids: HashMap<Edge, String>,
}

impl<'a> FlowGraph<'a> {
    fn new(
        client: &'a TestClient,
        token: &'a str,
        setup: &'a FlowSetup,
        edges: &'a [Edge],
    ) -> Self {
        Self {
            client,
            token,
            setup,
            edges,
            transaction_ids: HashMap::new(),
            confirmation_entry_ids: HashMap::new(),
        }
    }

    /// Creates the transactions and links their entries. An edge is linked once both of its
    /// transactions exist.
    async fn add(&mut self, names: &[&'static str]) {
        for &name in names {
            let entries = create_entries(
                self.client,
                self.token,
                &self.transaction_request(name),
                false,
            )
            .await;
            for entry in entries
                .iter()
                .filter(|entry| entry.account_id == self.setup.linking.config.account_id)
            {
                process_success(self.client, self.token, entry).await;
                if entry.transformation_id.as_ref()
                    == Some(&self.setup.linking.confirmation_transformation_id)
                {
                    self.confirmation_entry_ids
                        .insert(self.edge_of(entry), entry.entry_id.clone());
                }
            }
            self.transaction_ids
                .insert(name, entries[0].transaction_id.clone());
        }
    }

    fn transaction_request(&self, name: &str) -> TransactionRequest {
        let linking = &self.setup.linking;
        let mut entries = Vec::new();
        let mut total = 0.0;
        for &edge in self.edges {
            let transformation_id = if edge.0 == name {
                &linking.confirmation_transformation_id
            } else if edge.1 == name {
                &linking.transaction_transformation_id
            } else {
                continue;
            };
            let value = edge_value(edge);
            entries.push(TransactionEntry::Direct(DirectTransactionEntry {
                account_id: linking.config.account_id.clone(),
                entry_type: BalanceDirection::Debit,
                amount: FloatMajorUnit::new(10.0),
                currency: Currency::USD,
                effective_at: common_utils::date_time::now(),
                metadata: Secret::new(json!({"reference": value})),
                staging_entry_id: None,
                transformation_id: Some(transformation_id.clone()),
                order_id: value,
            }));
            total += 10.0;
        }
        entries.push(TransactionEntry::Direct(DirectTransactionEntry {
            account_id: linking.balancing_account_id.clone(),
            entry_type: BalanceDirection::Credit,
            amount: FloatMajorUnit::new(total),
            currency: Currency::USD,
            effective_at: common_utils::date_time::now(),
            metadata: Secret::new(json!({"reference": name})),
            staging_entry_id: None,
            transformation_id: None,
            order_id: name.to_owned(),
        }));
        TransactionRequest {
            rule_id: self.rule_id(name).to_owned(),
            entries,
        }
    }

    fn rule_id(&self, name: &str) -> &str {
        match name.chars().next() {
            Some('p') => &self.setup.payment_rule_id,
            Some('s') => &self.setup.settlement_rule_id,
            Some('b') => &self.setup.bank_rule_id,
            Some('l') => &self.setup.ledger_rule_id,
            _ => panic!("Unknown transaction {name}"),
        }
    }

    fn link_config_id(&self, (from, _): Edge) -> &str {
        match from.chars().next() {
            Some('p') => &self.setup.payment_link_config_id,
            Some('s') => &self.setup.settlement_link_config_id,
            Some('b') => &self.setup.bank_link_config_id,
            _ => panic!("No link config leaves {from}"),
        }
    }

    fn edge_of(&self, entry: &GetEntryResponse) -> Edge {
        *self
            .edges
            .iter()
            .find(|&&edge| edge_value(edge) == entry.order_id)
            .unwrap()
    }

    /// The edge's entry link, checked to be the only link of the edge's confirmation entry.
    async fn link_id(&self, edge: Edge) -> String {
        let links =
            linked_entries(self.client, self.token, &self.confirmation_entry_ids[&edge]).await;
        assert_eq!(links.len(), 1, "{edge:?}");
        assert_eq!(links[0].entry.transaction_id, self.transaction_ids[edge.1]);
        assert_eq!(links[0].link_config_id, self.link_config_id(edge));
        links[0].entry_link_id.clone()
    }

    /// Every edge with its entry link, in edge order or reversed.
    async fn links(&self, reverse: bool) -> Vec<(Edge, String)> {
        let mut links = Vec::new();
        for &edge in self.edges {
            links.push((edge, self.link_id(edge).await));
        }
        if reverse {
            links.reverse();
        }
        links
    }

    fn path(&self, transaction_ids: &[String]) -> String {
        transaction_ids
            .iter()
            .map(|transaction_id| {
                self.transaction_ids
                    .iter()
                    .find_map(|(name, id)| (id == transaction_id).then_some(*name))
                    .unwrap_or_else(|| panic!("Unexpected transaction {transaction_id}"))
            })
            .collect::<Vec<_>>()
            .join(" → ")
    }

    /// The config's stored flows, oldest first, as `(transaction flow id, path)`.
    async fn stored_flows(&self, flow_config: &GetFlowConfigResponse) -> Vec<(String, String)> {
        let response = self
            .client
            .get(&format!(
                "/flow_configs/{}/transaction_flows",
                flow_config.flow_config_id
            ))
            .with_admin_key()
            .send()
            .await;
        let flows: Vec<GetTransactionFlowResponse> = self.client.expect_success(response).await;
        flows
            .into_iter()
            .map(|flow| {
                assert!(flow.transaction_flow_id.starts_with("txn_flow_"));
                assert_eq!(flow.flow_config_id, flow_config.flow_config_id);
                assert_eq!(flow.profile_id, flow_config.profile_id);
                assert_eq!(
                    flow.transaction_ids.first(),
                    Some(&flow.anchor_transaction_id)
                );
                let path = self.path(&flow.transaction_ids);
                (flow.transaction_flow_id, path)
            })
            .collect()
    }

    async fn stored_paths(&self, flow_config: &GetFlowConfigResponse) -> Vec<String> {
        let mut paths: Vec<String> = self
            .stored_flows(flow_config)
            .await
            .into_iter()
            .map(|(_, path)| path)
            .collect();
        paths.sort();
        paths
    }
}

fn edge_value((from, to): Edge) -> String {
    format!("{from}-{to}")
}

fn crosses(path: &str, (from, to): Edge) -> bool {
    path.split(" → ")
        .collect::<Vec<_>>()
        .windows(2)
        .any(|pair| pair == [from, to])
}

fn transaction_names(edges: &[Edge]) -> Vec<&'static str> {
    let mut names = Vec::new();
    for &(from, to) in edges {
        for name in [from, to] {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

async fn process_link(client: &TestClient, entry_link_id: &str) -> FlowTriggerResponse {
    let response = client
        .post(&format!("/flow_processor/{entry_link_id}/process"))
        .with_admin_key()
        .send()
        .await;
    assert_eq!(response.status(), 200, "{}", response.text().await.unwrap());
    client.expect_success(response).await
}

async fn process_link_success(client: &TestClient, entry_link_id: &str) {
    let result = process_link(client, entry_link_id).await;
    assert!(matches!(result, FlowTriggerResponse::Success), "{result:?}");
}

async fn get_entry_link(client: &TestClient, entry_link_id: &str) -> GetEntryLinkResponse {
    let response = client
        .get(&format!("/entry_link/{entry_link_id}"))
        .with_admin_key()
        .send()
        .await;
    let entry_link: GetEntryLinkResponse = client.expect_success(response).await;
    assert_eq!(entry_link.entry_link_id, entry_link_id);
    entry_link
}

async fn process_link_failure(client: &TestClient, entry_link_id: &str, reason: &str) {
    match process_link(client, entry_link_id).await {
        FlowTriggerResponse::Failure(actual) => assert_eq!(actual, reason),
        FlowTriggerResponse::Success => panic!("Expected flow processing to fail: {reason}"),
    }
}

async fn enqueue_link(client: &TestClient, token: &str, entry_link_id: &str) -> reqwest::Response {
    client
        .post(&format!("/flow_processor/{entry_link_id}/enqueue"))
        .with_auth(token)
        .send()
        .await
}

async fn assert_flow_state(
    client: &TestClient,
    entry_link_id: &str,
    flow_status: DomainEntryLinkFlowStatus,
    flow_data: EntryLinkFlowDataV1,
) {
    let entry_link = get_entry_link(client, entry_link_id).await;
    assert_eq!(entry_link.flow_status, flow_status);
    assert_eq!(entry_link.flow_data, EntryLinkFlowData::V1(flow_data));
}

async fn assert_processed(client: &TestClient, entry_link_id: &str) {
    assert_flow_state(
        client,
        entry_link_id,
        DomainEntryLinkFlowStatus::Processed,
        EntryLinkFlowDataV1::Processed,
    )
    .await;
}

async fn assert_pending(client: &TestClient, entry_link_id: &str) {
    assert_flow_state(
        client,
        entry_link_id,
        DomainEntryLinkFlowStatus::Pending,
        EntryLinkFlowDataV1::Pending,
    )
    .await;
}

async fn assert_failed_without_flow_config(client: &TestClient, entry_link_id: &str) {
    assert_flow_state(
        client,
        entry_link_id,
        DomainEntryLinkFlowStatus::Failed(EntryLinkFlowFailureData::NoFlowConfigFound),
        EntryLinkFlowDataV1::Failed(FlowFailureData::V1(FlowFailureDataV1 {
            error_type: FlowProcessingErrorType::V1(FlowProcessingErrorTypeV1::NoFlowConfigFound),
        })),
    )
    .await;
}

#[rstest]
#[case::single(&[("p1", "s1")], &["p1 → s1"])]
#[case::chain(&[("p1", "s1"), ("s1", "b1")], &["p1 → s1 → b1"])]
#[case::split(&[("p1", "s1"), ("p1", "s2")], &["p1 → s1", "p1 → s2"])]
#[case::split_that_rejoins(
    &[("p1", "s1"), ("p1", "s2"), ("s1", "b1"), ("s2", "b1")],
    &["p1 → s1 → b1", "p1 → s2 → b1"]
)]
#[case::merge_of_two_anchors(
    &[("p1", "s1"), ("p2", "s1"), ("s1", "b1")],
    &["p1 → s1 → b1", "p2 → s1 → b1"]
)]
#[case::uneven_branches(
    &[("p1", "s1"), ("s1", "b1"), ("p1", "s2")],
    &["p1 → s1 → b1", "p1 → s2"]
)]
#[case::long_chain(
    &[("p1", "s1"), ("s1", "b1"), ("b1", "l1")],
    &["p1 → s1 → b1 → l1"]
)]
#[case::split_that_rejoins_above_a_later_link(
    &[("p1", "s1"), ("p1", "s2"), ("s1", "b1"), ("s2", "b1"), ("b1", "l1")],
    &["p1 → s1 → b1 → l1", "p1 → s2 → b1 → l1"]
)]
#[actix_web::test]
async fn stores_every_complete_path_in_any_processing_order(
    #[case] edges: &[Edge],
    #[case] expected_paths: &[&str],
    #[values(false, true)] reverse: bool,
) {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("Flow merchant", "Flow profile").await;
    let setup = setup_flows(&client, &token, &merchant_id, &profile_id).await;
    let config = create_flow_config(&client, &token, &setup.payment_flow_request()).await;
    let mut graph = FlowGraph::new(&client, &token, &setup, edges);
    graph.add(&transaction_names(edges)).await;
    let links = graph.links(reverse).await;
    let mut expected_paths = expected_paths.to_vec();
    expected_paths.sort_unstable();

    let mut stored_flows: Vec<(String, String)> = Vec::new();
    for (edge, link_id) in &links {
        process_link_success(&client, link_id).await;

        // Every link exists before processing starts. A link refreshes every anchor above it
        // and walks the links still pending, so each path through it is stored at once, rows
        // only ever hold complete paths, and stored rows are never rewritten.
        let flows = graph.stored_flows(&config).await;
        let paths: Vec<&str> = flows.iter().map(|(_, path)| path.as_str()).collect();
        for path in expected_paths.iter().filter(|path| crosses(path, *edge)) {
            assert!(
                paths.contains(path),
                "{edge:?} left {path} unstored: {paths:?}"
            );
        }
        assert!(
            paths.iter().all(|path| expected_paths.contains(path)),
            "{paths:?}"
        );
        assert!(
            stored_flows.iter().all(|flow| flows.contains(flow)),
            "{stored_flows:?} became {flows:?}"
        );
        stored_flows = flows;
    }

    assert_eq!(graph.stored_paths(&config).await, expected_paths);
    for (_, link_id) in &links {
        assert_processed(&client, link_id).await;
    }
}

#[actix_web::test]
async fn a_stored_flow_is_extended_in_place_as_links_arrive() {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("Flow merchant", "Flow profile").await;
    let setup = setup_flows(&client, &token, &merchant_id, &profile_id).await;
    let config = create_flow_config(&client, &token, &setup.payment_flow_request()).await;
    let edges = [("p1", "s1"), ("s1", "b1"), ("s1", "b2")];
    let mut graph = FlowGraph::new(&client, &token, &setup, &edges);

    graph.add(&["p1", "s1"]).await;
    process_link_success(&client, &graph.link_id(("p1", "s1")).await).await;
    let flows = graph.stored_flows(&config).await;
    assert_eq!(flows.len(), 1);
    let (flow_id, path) = &flows[0];
    assert_eq!(path, "p1 → s1");

    graph.add(&["b1"]).await;
    process_link_success(&client, &graph.link_id(("s1", "b1")).await).await;
    assert_eq!(
        graph.stored_flows(&config).await,
        [(flow_id.clone(), "p1 → s1 → b1".to_owned())]
    );

    graph.add(&["b2"]).await;
    process_link_success(&client, &graph.link_id(("s1", "b2")).await).await;
    let flows = graph.stored_flows(&config).await;
    assert_eq!(flows.len(), 2);
    assert_eq!(flows[0], (flow_id.clone(), "p1 → s1 → b1".to_owned()));
    assert_ne!(&flows[1].0, flow_id);
    assert_eq!(flows[1].1, "p1 → s1 → b2");
}

#[actix_web::test]
async fn a_link_without_an_anchor_stores_nothing_until_its_upstream_link_arrives() {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("Flow merchant", "Flow profile").await;
    let setup = setup_flows(&client, &token, &merchant_id, &profile_id).await;
    let config = create_flow_config(&client, &token, &setup.payment_flow_request()).await;
    let edges = [("p1", "s1"), ("s1", "b1")];
    let mut graph = FlowGraph::new(&client, &token, &setup, &edges);

    graph.add(&["s1", "b1"]).await;
    let settlement_link_id = graph.link_id(("s1", "b1")).await;
    process_link_success(&client, &settlement_link_id).await;
    assert!(graph.stored_flows(&config).await.is_empty());
    assert_processed(&client, &settlement_link_id).await;

    graph.add(&["p1"]).await;
    process_link_success(&client, &graph.link_id(("p1", "s1")).await).await;
    assert_eq!(graph.stored_paths(&config).await, ["p1 → s1 → b1"]);
}

#[rstest]
#[case::entry_link_read("GET", "/entry_link/elink_unknown", 404, Some("EL_2401"))]
#[case::transaction_flows_read(
    "GET",
    "/flow_configs/flow_cfg_unknown/transaction_flows",
    200,
    None
)]
#[case::processing("POST", "/flow_processor/elink_unknown/process", 404, Some("FP_2201"))]
#[actix_web::test]
async fn flow_admin_routes_require_the_admin_key(
    #[case] method: &str,
    #[case] path: &str,
    #[case] admin_status: u16,
    #[case] admin_error_code: Option<&str>,
) {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (_, _, token) = client.bootstrap("Flow merchant", "Flow profile").await;
    let request = || match method {
        "GET" => client.get(path),
        _ => client.post(path),
    };

    assert_eq!(request().send().await.status(), 401);
    assert_eq!(request().with_auth(&token).send().await.status(), 401);
    let response = request()
        .header("Authorization", "admin-api-key=invalid")
        .send()
        .await;
    assert_eq!(response.status(), 401);

    let response = request().with_admin_key().send().await;
    assert_eq!(response.status(), admin_status);
    let body: Value = response.json().await.unwrap();
    match admin_error_code {
        Some(code) => assert_eq!(body["error"]["code"], code, "{body}"),
        None => assert_eq!(body, json!([])),
    }
}

async fn flow_processor_status(client: &TestClient) -> FlowProcessorStatusResponse {
    let response = client
        .get("/flow_processor/status")
        .with_admin_key()
        .send()
        .await;
    client.expect_success(response).await
}

#[actix_web::test]
async fn the_flow_processor_starts_stopped() {
    let app = TestApp::new().await;
    let client = app.api_client();
    let status = flow_processor_status(&client).await;
    assert_eq!(status.status, FlowProcessorStatus::Stopped);
    assert_eq!(status.processing_mode, ProcessorMode::Global);
    assert_eq!(status.max_active_lanes, 1);
    assert!(status.activity.lanes_being_worked.is_empty());
    assert_eq!(status.activity.lanes_waiting, 0);
    assert_eq!(status.activity.last_discovery_at, None);
}

#[actix_web::test]
async fn flow_processor_accepts_partial_updates_and_rejects_excessive_concurrency() {
    let app = TestApp::new().await;
    let client = app.api_client();
    let update = |body: Value| {
        client
            .post("/flow_processor/status")
            .with_admin_key()
            .json(&body)
            .send()
    };

    let response = update(json!({"processing_mode": "lanes", "max_active_lanes": 4})).await;
    assert_eq!(response.status(), 200);
    assert_eq!(update(json!({"status": "stopped"})).await.status(), 200);
    let response = update(json!({"processing_mode": "global", "max_active_lanes": 65})).await;
    assert_api_error(response, 400, "FP_2203").await;

    let status = flow_processor_status(&client).await;
    assert_eq!(status.status, FlowProcessorStatus::Stopped);
    assert_eq!(status.processing_mode, ProcessorMode::Lanes);
    assert_eq!(status.max_active_lanes, 4);
    assert_eq!(
        update(json!({"processing_mode": "global"})).await.status(),
        200
    );
    assert_eq!(
        flow_processor_status(&client).await.processing_mode,
        ProcessorMode::Global
    );
}

#[derive(Debug, Clone, Copy)]
enum MissingFlowConfig {
    Absent,
    Inactive,
    NotListingTheLink,
}

#[rstest]
#[case::no_config(MissingFlowConfig::Absent)]
#[case::inactive_config(MissingFlowConfig::Inactive)]
#[case::config_without_the_link_config(MissingFlowConfig::NotListingTheLink)]
#[actix_web::test]
async fn a_link_no_active_config_lists_fails_and_is_enqueued_once_one_does(
    #[case] missing: MissingFlowConfig,
) {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("Flow merchant", "Flow profile").await;
    let setup = setup_flows(&client, &token, &merchant_id, &profile_id).await;
    let existing_config = match missing {
        MissingFlowConfig::Absent => None,
        MissingFlowConfig::Inactive => {
            let config = create_flow_config(&client, &token, &setup.payment_flow_request()).await;
            Some(
                update_flow_config(
                    &client,
                    &token,
                    &config.flow_config_id,
                    &json!({"is_active": false}),
                )
                .await,
            )
        }
        MissingFlowConfig::NotListingTheLink => Some(
            create_flow_config(
                &client,
                &token,
                &flow_config_request(
                    &setup.settlement_rule_id,
                    &[(
                        &setup.settlement_rule_id,
                        &[&setup.settlement_link_config_id],
                    )],
                ),
            )
            .await,
        ),
    };
    let edges = [("p1", "s1")];
    let mut graph = FlowGraph::new(&client, &token, &setup, &edges);
    graph.add(&["p1", "s1"]).await;
    let link_id = graph.link_id(("p1", "s1")).await;
    assert_pending(&client, &link_id).await;

    process_link_failure(&client, &link_id, NO_FLOW_CONFIG_FOUND).await;

    assert_failed_without_flow_config(&client, &link_id).await;
    let response = client
        .post(&format!("/flow_processor/{link_id}/process"))
        .with_admin_key()
        .send()
        .await;
    assert_api_error(response, 400, "FP_2202").await;

    let config = match (missing, &existing_config) {
        (MissingFlowConfig::Inactive, Some(inactive_config)) => {
            update_flow_config(
                &client,
                &token,
                &inactive_config.flow_config_id,
                &json!({"is_active": true}),
            )
            .await
        }
        _ => create_flow_config(&client, &token, &setup.payment_flow_request()).await,
    };
    let response = enqueue_link(&client, &token, &link_id).await;
    assert_eq!(response.status(), 200);
    assert_pending(&client, &link_id).await;
    assert_api_error(
        enqueue_link(&client, &token, &link_id).await,
        400,
        "FP_2202",
    )
    .await;
    process_link_success(&client, &link_id).await;

    assert_eq!(graph.stored_paths(&config).await, ["p1 → s1"]);
    assert_processed(&client, &link_id).await;
    if let (MissingFlowConfig::NotListingTheLink, Some(unlisting_config)) =
        (missing, &existing_config)
    {
        assert!(graph.stored_flows(unlisting_config).await.is_empty());
    }
}

#[actix_web::test]
async fn a_deactivated_config_stops_growing_and_catches_up_on_the_next_link() {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("Flow merchant", "Flow profile").await;
    let setup = setup_flows(&client, &token, &merchant_id, &profile_id).await;
    let config = create_flow_config(&client, &token, &setup.payment_flow_request()).await;
    let edges = [("p1", "s1"), ("s1", "b1"), ("s1", "b2")];
    let mut graph = FlowGraph::new(&client, &token, &setup, &edges);
    graph.add(&["p1", "s1"]).await;
    process_link_success(&client, &graph.link_id(("p1", "s1")).await).await;
    let flows = graph.stored_flows(&config).await;
    assert_eq!(flows.len(), 1);
    let flow_id = flows[0].0.clone();

    update_flow_config(
        &client,
        &token,
        &config.flow_config_id,
        &json!({"is_active": false}),
    )
    .await;
    graph.add(&["b1"]).await;
    let missed_link_id = graph.link_id(("s1", "b1")).await;
    process_link_failure(&client, &missed_link_id, NO_FLOW_CONFIG_FOUND).await;
    assert_eq!(
        graph.stored_flows(&config).await,
        [(flow_id.clone(), "p1 → s1".to_owned())]
    );

    update_flow_config(
        &client,
        &token,
        &config.flow_config_id,
        &json!({"is_active": true}),
    )
    .await;
    graph.add(&["b2"]).await;
    process_link_success(&client, &graph.link_id(("s1", "b2")).await).await;

    // The refresh walks the missed link too. Which new path extends the stored row is
    // not part of the contract, only that the row is extended rather than replaced.
    assert_eq!(
        graph.stored_paths(&config).await,
        ["p1 → s1 → b1", "p1 → s1 → b2"]
    );
    let flows = graph.stored_flows(&config).await;
    let (_, extended_path) = flows.iter().find(|(id, _)| *id == flow_id).unwrap();
    assert!(extended_path.starts_with("p1 → s1 → b"), "{extended_path}");
    assert_failed_without_flow_config(&client, &missed_link_id).await;
}

#[rstest]
#[actix_web::test]
async fn every_active_config_that_lists_a_link_stores_its_own_flows(
    #[values(false, true)] reverse: bool,
) {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("Flow merchant", "Flow profile").await;
    let setup = setup_flows(&client, &token, &merchant_id, &profile_id).await;
    let full_config = create_flow_config(&client, &token, &setup.payment_flow_request()).await;
    let payment_config = create_flow_config(
        &client,
        &token,
        &flow_config_request(
            &setup.payment_rule_id,
            &[(&setup.payment_rule_id, &[&setup.payment_link_config_id])],
        ),
    )
    .await;
    let settlement_config = create_flow_config(
        &client,
        &token,
        &flow_config_request(
            &setup.settlement_rule_id,
            &[(
                &setup.settlement_rule_id,
                &[&setup.settlement_link_config_id],
            )],
        ),
    )
    .await;
    let edges = [("p1", "s1"), ("s1", "b1")];
    let mut graph = FlowGraph::new(&client, &token, &setup, &edges);
    graph.add(&transaction_names(&edges)).await;
    let expected_paths = [
        ("full", &full_config, "p1 → s1 → b1"),
        ("payment links only", &payment_config, "p1 → s1"),
        ("settlement-anchored", &settlement_config, "s1 → b1"),
    ];

    for (edge, link_id) in graph.links(reverse).await {
        process_link_success(&client, &link_id).await;

        // Each config that lists the link refreshes on it, so its path through the link is
        // stored at once.
        for (label, config, path) in expected_paths {
            if crosses(path, edge) {
                assert!(
                    graph.stored_paths(config).await.contains(&path.to_owned()),
                    "{edge:?} left {path} unstored in the {label} config"
                );
            }
        }
    }

    for (label, config, path) in expected_paths {
        assert_eq!(graph.stored_paths(config).await, [path], "{label} config");
    }
}

#[actix_web::test]
async fn enqueue_accepts_only_failed_links_of_the_callers_profile() {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("Flow merchant", "Flow profile").await;
    let setup = setup_flows(&client, &token, &merchant_id, &profile_id).await;
    let edges = [("p1", "s1")];
    let mut graph = FlowGraph::new(&client, &token, &setup, &edges);
    graph.add(&["p1", "s1"]).await;
    let link_id = graph.link_id(("p1", "s1")).await;
    let (_, _, other_token) = client
        .bootstrap("Other flow merchant", "Other flow profile")
        .await;

    assert_api_error(
        enqueue_link(&client, &token, &link_id).await,
        400,
        "FP_2202",
    )
    .await;
    assert_pending(&client, &link_id).await;

    process_link_failure(&client, &link_id, NO_FLOW_CONFIG_FOUND).await;
    assert_error_message(
        enqueue_link(&client, &other_token, &link_id).await,
        404,
        "FP_2201",
        "Entry link not found",
    )
    .await;
    assert_error_message(
        enqueue_link(&client, &token, "elink_unknown").await,
        404,
        "FP_2201",
        "Entry link not found",
    )
    .await;
    assert_failed_without_flow_config(&client, &link_id).await;

    create_flow_config(&client, &token, &setup.payment_flow_request()).await;
    assert_eq!(enqueue_link(&client, &token, &link_id).await.status(), 200);
    process_link_success(&client, &link_id).await;
    assert_api_error(
        enqueue_link(&client, &token, &link_id).await,
        400,
        "FP_2202",
    )
    .await;
    assert_processed(&client, &link_id).await;
}

async fn profile_pending_entries(client: &TestClient, token: &str, profile_id: &str) -> u64 {
    let response = client
        .get(&format!(
            "/business_profiles/{profile_id}/flow_processor/status"
        ))
        .with_auth(token)
        .send()
        .await;
    let status: FlowStatusResponse = client.expect_success(response).await;
    assert_eq!(status.processor_status, FlowProcessorStatus::Stopped);
    status.pending_entry_links
}

async fn linking_pending_entries(client: &TestClient, token: &str, profile_id: &str) -> u64 {
    let response = client
        .get(&format!(
            "/business_profiles/{profile_id}/linking_processor/status"
        ))
        .with_auth(token)
        .send()
        .await;
    let status: LinkingStatusResponse = client.expect_success(response).await;
    status.pending_entries
}

#[actix_web::test]
async fn flow_status_counts_only_links_pending_flow_processing() {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("Flow merchant", "Flow profile").await;
    assert_eq!(
        profile_pending_entries(&client, &token, &profile_id).await,
        0
    );
    let setup = setup_flows(&client, &token, &merchant_id, &profile_id).await;
    let edges = [("p1", "s1")];
    let mut graph = FlowGraph::new(&client, &token, &setup, &edges);
    graph.add(&["p1", "s1"]).await;
    let link_id = graph.link_id(("p1", "s1")).await;
    let with_pending_link = profile_pending_entries(&client, &token, &profile_id).await;
    assert_eq!(with_pending_link, 1);
    let linking_pending = linking_pending_entries(&client, &token, &profile_id).await;
    assert!(linking_pending > 0);

    process_link_failure(&client, &link_id, NO_FLOW_CONFIG_FOUND).await;
    assert_eq!(
        linking_pending_entries(&client, &token, &profile_id).await,
        linking_pending
    );
    let after_processing = profile_pending_entries(&client, &token, &profile_id).await;
    assert_eq!(after_processing + 1, with_pending_link);

    assert_eq!(enqueue_link(&client, &token, &link_id).await.status(), 200);
    assert_eq!(
        profile_pending_entries(&client, &token, &profile_id).await,
        with_pending_link
    );

    let (_, other_profile_id, other_token) = client
        .bootstrap("Other flow merchant", "Other flow profile")
        .await;
    assert_eq!(
        profile_pending_entries(&client, &other_token, &other_profile_id).await,
        0
    );

    let path = format!("/business_profiles/{profile_id}/flow_processor/status");
    assert_eq!(client.get(&path).send().await.status(), 401);
    assert_eq!(
        client
            .get(&path)
            .with_auth(&other_token)
            .send()
            .await
            .status(),
        401
    );

    create_flow_config(&client, &token, &setup.payment_flow_request()).await;
    process_link_success(&client, &link_id).await;
    assert_eq!(
        profile_pending_entries(&client, &token, &profile_id).await,
        0
    );
    assert_eq!(
        linking_pending_entries(&client, &token, &profile_id).await,
        linking_pending
    );
}

#[rstest]
#[case::pending(false, Some("No longer needed"))]
#[case::failed(true, None)]
#[actix_web::test]
async fn void_flow_is_terminal_and_preserves_links_and_paths(
    #[case] failed: bool,
    #[case] reason: Option<&str>,
) {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("Void flow", "Void profile").await;
    let setup = setup_flows(&client, &token, &merchant_id, &profile_id).await;
    let edges = [("p1", "s1"), ("s1", "b1")];
    let mut graph = FlowGraph::new(&client, &token, &setup, &edges);
    graph.add(&["p1", "s1", "b1"]).await;
    let id = graph.link_id(edges[1]).await;
    if failed {
        process_link_failure(&client, &id, NO_FLOW_CONFIG_FOUND).await;
    }
    let config = create_flow_config(&client, &token, &setup.payment_flow_request()).await;
    let processed_id = graph.link_id(edges[0]).await;
    process_link_success(&client, &processed_id).await;
    let paths_before = graph.stored_flows(&config).await;
    assert_eq!(paths_before.len(), 1);
    let before = serde_json::to_value(get_entry_link(&client, &id).await).unwrap();
    let links_before = serde_json::to_value(
        linked_entries(&client, &token, &graph.confirmation_entry_ids[&edges[1]]).await,
    )
    .unwrap();
    let (_, _, other_token) = client.bootstrap("Other flow", "Other profile").await;
    for (auth, target) in [(&other_token, id.as_str()), (&token, "elink_unknown")] {
        assert_api_error(
            client
                .put(&format!("/flow_processor/{target}/void"))
                .with_auth(auth)
                .json(&VoidFlowRequest {
                    reason: reason.map(str::to_owned),
                })
                .send()
                .await,
            404,
            "FP_2201",
        )
        .await;
    }
    assert_eq!(
        client
            .put(&format!("/flow_processor/{id}/void"))
            .with_auth(&token)
            .json(&VoidFlowRequest {
                reason: reason.map(str::to_owned)
            })
            .send()
            .await
            .status(),
        200
    );
    let after = serde_json::to_value(get_entry_link(&client, &id).await).unwrap();
    assert_eq!(after["flow_status"], json!({"status": "void"}));
    let actor = after["flow_data"]["modified_by"].as_str().unwrap();
    assert!(!actor.is_empty());
    assert_eq!(
        after["flow_data"],
        json!({
            "data_version":"v1", "status":"void", "void_data_version":"v1",
            "reason":reason, "modified_by":actor,
        })
    );
    let mut preserved = after.clone();
    for field in ["flow_status", "flow_data", "last_modified_at"] {
        preserved[field] = before[field].clone();
    }
    assert_eq!(preserved, before);
    for target in [&id, &processed_id] {
        assert_api_error(
            client
                .put(&format!("/flow_processor/{target}/void"))
                .with_auth(&token)
                .json(&VoidFlowRequest {
                    reason: Some("overwrite".to_owned()),
                })
                .send()
                .await,
            400,
            "FP_2202",
        )
        .await;
    }
    assert_api_error(enqueue_link(&client, &token, &id).await, 400, "FP_2202").await;
    assert_api_error(
        client
            .post(&format!("/flow_processor/{id}/process"))
            .with_admin_key()
            .send()
            .await,
        400,
        "FP_2202",
    )
    .await;
    assert_eq!(
        serde_json::to_value(get_entry_link(&client, &id).await).unwrap(),
        after
    );
    assert_eq!(graph.stored_flows(&config).await, paths_before);
    assert_eq!(
        serde_json::to_value(
            linked_entries(&client, &token, &graph.confirmation_entry_ids[&edges[1]],).await
        )
        .unwrap(),
        links_before
    );
}

#[actix_web::test]
async fn void_flow_bulk_deduplicates_and_isolates_partial_results() {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("Bulk flow", "Bulk profile").await;
    let setup = setup_flows(&client, &token, &merchant_id, &profile_id).await;
    let edges = [("p1", "s1"), ("p2", "s2"), ("p3", "s3")];
    let mut graph = FlowGraph::new(&client, &token, &setup, &edges);
    graph.add(&["p1", "s1", "p2", "s2", "p3", "s3"]).await;
    let pending = graph.link_id(edges[0]).await;
    let failed = graph.link_id(edges[1]).await;
    let processed = graph.link_id(edges[2]).await;
    process_link_failure(&client, &failed, NO_FLOW_CONFIG_FOUND).await;
    let config = create_flow_config(&client, &token, &setup.payment_flow_request()).await;
    process_link_success(&client, &processed).await;
    let paths_before = graph.stored_flows(&config).await;
    assert_eq!(paths_before.len(), 1);
    let (_, _, other_token) = client.bootstrap("Foreign flow", "Foreign profile").await;
    let response = client
        .post("/flow_processor/bulk_operations")
        .with_auth(&other_token)
        .json(&FlowBulkOperationRequest {
            action: FlowBulkAction::Void { reason: None },
            selection: FlowBulkSelection::Ids {
                ids: vec![pending.clone(), "elink_unknown".to_owned()],
            },
        })
        .send()
        .await;
    assert_eq!(response.status(), 200);
    let foreign: Vec<BulkOperationResultItem> = client.expect_success(response).await;
    assert_eq!(foreign.len(), 2);
    assert!(matches!(
        &foreign[0].status,
        BulkResultStatus::Failed {
            logical_id: None,
            ..
        }
    ));
    assert_eq!(foreign[0].status, foreign[1].status);

    let response = client
        .post("/flow_processor/bulk_operations")
        .with_auth(&token)
        .json(&FlowBulkOperationRequest {
            action: FlowBulkAction::Void { reason: None },
            selection: FlowBulkSelection::Ids {
                ids: vec![
                    pending.clone(),
                    failed.clone(),
                    processed.clone(),
                    pending.clone(),
                    "elink_unknown".to_owned(),
                ],
            },
        })
        .send()
        .await;
    assert_eq!(response.status(), 200);
    let results: Vec<BulkOperationResultItem> = client.expect_success(response).await;
    assert_eq!(results.len(), 4);
    for id in [&pending, &failed] {
        assert_eq!(
            results
                .iter()
                .find(|item| &item.primary_id == id)
                .unwrap()
                .status,
            BulkResultStatus::Success {
                logical_id: id.clone()
            }
        );
        let entry_link = get_entry_link(&client, id).await;
        assert_eq!(entry_link.flow_status, DomainEntryLinkFlowStatus::Void);
        let data = serde_json::to_value(entry_link.flow_data).unwrap();
        assert_eq!(data["reason"], Value::Null);
        assert_eq!(data["void_data_version"], "v1");
        assert!(data["modified_by"]
            .as_str()
            .is_some_and(|actor| !actor.is_empty()));
    }
    assert!(
        matches!(&results.iter().find(|item| item.primary_id == processed).unwrap().status,
        BulkResultStatus::Skipped { logical_id, .. } if logical_id == &processed)
    );
    assert!(matches!(
        &results
            .iter()
            .find(|item| item.primary_id == "elink_unknown")
            .unwrap()
            .status,
        BulkResultStatus::Failed {
            logical_id: None,
            ..
        }
    ));
    assert_processed(&client, &processed).await;
    assert_eq!(graph.stored_flows(&config).await, paths_before);

    let response = client
        .post("/flow_processor/bulk_operations")
        .with_auth(&token)
        .json(&FlowBulkOperationRequest {
            action: FlowBulkAction::Void {
                reason: Some("overwrite".to_owned()),
            },
            selection: FlowBulkSelection::Ids {
                ids: vec![pending.clone(); 501],
            },
        })
        .send()
        .await;
    assert_eq!(response.status(), 200);
    let repeated: Vec<BulkOperationResultItem> = client.expect_success(response).await;
    assert_eq!(repeated.len(), 1);
    assert!(
        matches!(&repeated[0].status, BulkResultStatus::Skipped { logical_id, .. } if logical_id == &pending)
    );
    assert_eq!(
        serde_json::to_value(get_entry_link(&client, &pending).await.flow_data).unwrap()["reason"],
        Value::Null
    );
    let response = client
        .post("/flow_processor/bulk_operations")
        .with_auth(&token)
        .json(&FlowBulkOperationRequest {
            action: FlowBulkAction::Void { reason: None },
            selection: FlowBulkSelection::Ids {
                ids: (0..501)
                    .map(|i| format!("elink_missing_{i}"))
                    .collect::<Vec<_>>(),
            },
        })
        .send()
        .await;
    assert_eq!(response.status(), 200);
    let missing: Vec<BulkOperationResultItem> = client.expect_success(response).await;
    assert_eq!(missing.len(), 501);
    assert!(missing.iter().all(|item| matches!(
        &item.status,
        BulkResultStatus::Failed {
            logical_id: None,
            ..
        }
    )));
}

#[rstest]
#[case::pending(ApiEntryLinkFlowStatus::Pending)]
#[case::specific_failure(ApiEntryLinkFlowStatus::Failed(
    EntryLinkFlowFailureData::NoFlowConfigFound
))]
#[actix_web::test]
async fn void_flow_bulk_filters_status_link_config_and_profile(
    #[case] status: ApiEntryLinkFlowStatus,
) {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("Filter flow", "Filter profile").await;
    let setup = setup_flows(&client, &token, &merchant_id, &profile_id).await;
    let edges = [("p1", "s1"), ("p2", "s2"), ("p3", "s3"), ("s1", "b1")];
    let mut graph = FlowGraph::new(&client, &token, &setup, &edges);
    graph.add(&["p1", "s1", "p2", "s2", "p3", "s3", "b1"]).await;
    let pending = graph.link_id(edges[0]).await;
    let failed = graph.link_id(edges[1]).await;
    let processed = graph.link_id(edges[2]).await;
    let other_config = graph.link_id(edges[3]).await;
    process_link_failure(&client, &failed, NO_FLOW_CONFIG_FOUND).await;
    let config = create_flow_config(&client, &token, &setup.payment_flow_request()).await;
    process_link_success(&client, &processed).await;
    let paths_before = graph.stored_flows(&config).await;
    let payload = FlowBulkOperationRequest {
        action: FlowBulkAction::Void { reason: None },
        selection: FlowBulkSelection::Filters {
            filters: ApiListFlowEntryLinksFilters {
                status: Some(vec![status.clone()]),
                link_config_id: Some(setup.payment_link_config_id.clone()),
            },
        },
    };
    let (_, _, other_token) = client.bootstrap("Foreign filter", "Foreign profile").await;
    let response = client
        .post("/flow_processor/bulk_operations")
        .with_auth(&other_token)
        .json(&payload)
        .send()
        .await;
    assert_eq!(response.status(), 200);
    let foreign: Vec<BulkOperationResultItem> = client.expect_success(response).await;
    assert!(foreign.is_empty());

    let response = client
        .post("/flow_processor/bulk_operations")
        .with_auth(&token)
        .json(&payload)
        .send()
        .await;
    assert_eq!(response.status(), 200);
    let results: Vec<BulkOperationResultItem> = client.expect_success(response).await;
    let selected = if matches!(status, ApiEntryLinkFlowStatus::Pending) {
        &pending
    } else {
        &failed
    };
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].primary_id, *selected);
    assert_eq!(
        results[0].status,
        BulkResultStatus::Success {
            logical_id: selected.clone()
        }
    );
    assert_eq!(
        get_entry_link(&client, selected).await.flow_status,
        DomainEntryLinkFlowStatus::Void
    );
    if matches!(status, ApiEntryLinkFlowStatus::Pending) {
        assert_failed_without_flow_config(&client, &failed).await;
    } else {
        assert_pending(&client, &pending).await;
    }
    assert_pending(&client, &other_config).await;
    assert_processed(&client, &processed).await;
    assert_eq!(graph.stored_flows(&config).await, paths_before);
}

#[actix_web::test]
async fn transaction_bulk_void_only_updates_pending_flows_in_the_jwt_profile() {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant, profile, token) = client.bootstrap("Flow merchant", "Target profile").await;
    let setup = setup_flows(&client, &token, &merchant, &profile).await;
    let edges = [("p1", "s1"), ("p2", "s2"), ("p3", "s3"), ("s1", "b1")];
    let mut graph = FlowGraph::new(&client, &token, &setup, &edges);
    graph.add(&["p1", "s1", "p2", "s2", "p3", "s3", "b1"]).await;
    let pending = graph.link_id(edges[0]).await;
    let failed = graph.link_id(edges[1]).await;
    let processed = graph.link_id(edges[2]).await;
    let other_config = graph.link_id(edges[3]).await;
    process_link_failure(&client, &failed, NO_FLOW_CONFIG_FOUND).await;
    let config = create_flow_config(&client, &token, &setup.payment_flow_request()).await;
    process_link_success(&client, &processed).await;
    let paths = graph.stored_flows(&config).await;

    let (other_merchant, other_profile, other_token) =
        client.bootstrap("Other merchant", "Other profile").await;
    let other_setup = setup_flows(&client, &other_token, &other_merchant, &other_profile).await;
    let mut other = FlowGraph::new(&client, &other_token, &other_setup, &edges[..1]);
    other.add(&["p1", "s1"]).await;
    let foreign = other.link_id(edges[0]).await;

    let post = |body: &Value| {
        client
            .post("/transactions/bulk_operations")
            .with_auth(&token)
            .json(body)
    };
    let payload = json!({
        "action": {"void": {"reason": "Skip pending flows"}},
        "selection": {"selection_type": "pending_entry_links"}
    });
    let mut invalid = payload.clone();
    invalid["action"] = json!({"manual_post": {}});
    assert_api_error(post(&invalid).send().await, 400, "RE_1402").await;
    let mut override_profile = payload.clone();
    override_profile["selection"]["profile_id"] = json!(other_profile);
    assert_eq!(post(&override_profile).send().await.status(), 400);

    let results: Vec<BulkOperationResultItem> =
        client.expect_success(post(&payload).send().await).await;
    assert_eq!(results.len(), 2);
    for id in [&pending, &other_config] {
        assert!(results.contains(&BulkOperationResultItem {
            primary_id: id.clone(),
            status: BulkResultStatus::Success {
                logical_id: id.clone()
            },
        }));
        let link = get_entry_link(&client, id).await;
        assert_eq!(link.flow_status, DomainEntryLinkFlowStatus::Void);
        let data = serde_json::to_value(link.flow_data).unwrap();
        assert_eq!(data["reason"], "Skip pending flows");
        assert!(data["modified_by"]
            .as_str()
            .is_some_and(|user| !user.is_empty()));
    }
    let retry: Vec<BulkOperationResultItem> =
        client.expect_success(post(&payload).send().await).await;
    assert!(retry.is_empty());
    assert_pending(&client, &foreign).await;
    assert_failed_without_flow_config(&client, &failed).await;
    assert_processed(&client, &processed).await;
    assert_eq!(graph.stored_flows(&config).await, paths);
}
