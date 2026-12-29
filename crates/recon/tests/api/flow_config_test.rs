use api_models::{
    flow_config::{FlowConfigCreateRequest, GetFlowConfigResponse, RuleAdjacency},
    link_config::LinkConfigCreateRequest,
};
use common_utils::id_type::MerchantId;
use pretty_assertions::assert_eq;
use rstest::rstest;
use serde_json::{json, Value};

use crate::{
    api::{
        linking_processor_test::{create_config, setup_linking, update_config, LinkingSetup},
        recon_engine_test::types::{ReconRuleCustomConfig, ReconRuleEngine},
        recon_rule_test::create_test_recon_rule,
    },
    common::{TestApp, TestClient},
};

/// Rules and link configs for flows that run payment → settlement → bank → ledger.
///
/// A link config is listed under its confirmation rule, the upstream side of a flow, so
/// `setup_linking`'s confirmation rule is the payment rule and its transaction rule the
/// settlement rule.
pub struct FlowSetup {
    pub linking: LinkingSetup,
    pub payment_rule_id: String,
    pub settlement_rule_id: String,
    pub bank_rule_id: String,
    pub ledger_rule_id: String,
    pub payment_link_config_id: String,
    pub settlement_link_config_id: String,
    pub bank_link_config_id: String,
}

impl FlowSetup {
    pub fn payment_flow_request(&self) -> FlowConfigCreateRequest {
        flow_config_request(
            &self.payment_rule_id,
            &[
                (&self.payment_rule_id, &[&self.payment_link_config_id]),
                (&self.settlement_rule_id, &[&self.settlement_link_config_id]),
                (&self.bank_rule_id, &[&self.bank_link_config_id]),
            ],
        )
    }
}

pub async fn setup_flows(
    client: &TestClient,
    token: &str,
    merchant_id: &MerchantId,
    profile_id: &str,
) -> FlowSetup {
    let linking = setup_linking(client, token, merchant_id, profile_id).await;
    let mut rule_ids = Vec::new();
    for name in ["Bank rule", "Ledger rule"] {
        let rule = create_test_recon_rule(
            client,
            token,
            ReconRuleEngine::OneToOneSingleSingleV1(("PSP".to_owned(), "Bank".to_owned())),
            Some(name.to_owned()),
            None,
            None,
            ReconRuleCustomConfig::default(),
            vec![linking.config.account_id.clone()],
            vec![linking.balancing_account_id.clone()],
        )
        .await;
        rule_ids.push(rule.rule_id);
    }
    let [bank_rule_id, ledger_rule_id] = <[String; 2]>::try_from(rule_ids).unwrap();
    let payment_link_config_id = create_config(client, token, &linking.config).await;
    let settlement_link_config_id = create_config(
        client,
        token,
        &link_config_request(
            &linking,
            "Settlement linking",
            &linking.config.transaction_rule_id,
            &bank_rule_id,
            20,
        ),
    )
    .await;
    let bank_link_config_id = create_config(
        client,
        token,
        &link_config_request(&linking, "Bank linking", &bank_rule_id, &ledger_rule_id, 30),
    )
    .await;
    FlowSetup {
        payment_rule_id: linking.config.confirmation_rule_id.clone(),
        settlement_rule_id: linking.config.transaction_rule_id.clone(),
        bank_rule_id,
        ledger_rule_id,
        payment_link_config_id,
        settlement_link_config_id,
        bank_link_config_id,
        linking,
    }
}

fn link_config_request(
    linking: &LinkingSetup,
    name: &str,
    confirmation_rule_id: &str,
    transaction_rule_id: &str,
    priority: u8,
) -> LinkConfigCreateRequest {
    LinkConfigCreateRequest {
        name: name.to_owned(),
        confirmation_rule_id: confirmation_rule_id.to_owned(),
        transaction_rule_id: transaction_rule_id.to_owned(),
        priority,
        ..linking.config.clone()
    }
}

pub fn flow_config_request(
    anchor_rule_id: &str,
    adjacency: &[(&str, &[&str])],
) -> FlowConfigCreateRequest {
    FlowConfigCreateRequest {
        name: "Payment flow".to_owned(),
        description: "Payments through settlement to the bank".to_owned(),
        anchor_rule_id: anchor_rule_id.to_owned(),
        adjacency: adjacency
            .iter()
            .map(|(rule_id, link_config_ids)| RuleAdjacency {
                rule_id: (*rule_id).to_owned(),
                link_config_ids: link_config_ids
                    .iter()
                    .map(|link_config_id| (*link_config_id).to_owned())
                    .collect(),
            })
            .collect(),
    }
}

pub async fn create_flow_config(
    client: &TestClient,
    token: &str,
    request: &FlowConfigCreateRequest,
) -> GetFlowConfigResponse {
    let response = client
        .post("/flow_configs")
        .with_auth(token)
        .json(request)
        .send()
        .await;
    assert_eq!(response.status(), 201, "{}", response.text().await.unwrap());
    client.expect_success(response).await
}

pub async fn update_flow_config(
    client: &TestClient,
    token: &str,
    flow_config_id: &str,
    update: &Value,
) -> GetFlowConfigResponse {
    let response = client
        .put(&format!("/flow_configs/{flow_config_id}"))
        .with_auth(token)
        .json(update)
        .send()
        .await;
    assert_eq!(response.status(), 200, "{}", response.text().await.unwrap());
    client.expect_success(response).await
}

pub async fn assert_error_message(
    response: reqwest::Response,
    status: u16,
    code: &str,
    message: &str,
) {
    assert_eq!(response.status(), status);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["error"]["code"], code, "{body}");
    assert_eq!(body["error"]["message"], message, "{body}");
}

async fn get_flow_config(
    client: &TestClient,
    token: &str,
    flow_config_id: &str,
) -> reqwest::Response {
    client
        .get(&format!("/flow_configs/{flow_config_id}"))
        .with_auth(token)
        .send()
        .await
}

async fn list_flow_configs(
    client: &TestClient,
    token: &str,
    path: &str,
) -> Vec<GetFlowConfigResponse> {
    let response = client.get(path).with_auth(token).send().await;
    assert_eq!(response.status(), 200);
    client.expect_success(response).await
}

#[rstest]
#[case::active_link_configs(true)]
#[case::inactive_link_config(false)]
#[actix_web::test]
async fn create_returns_the_flow_config_and_get_reads_it_back(
    #[case] settlement_link_config_active: bool,
) {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("Flow merchant", "Flow profile").await;
    let setup = setup_flows(&client, &token, &merchant_id, &profile_id).await;
    if !settlement_link_config_active {
        update_config(
            &client,
            &token,
            &setup.settlement_link_config_id,
            json!({"is_active": false}),
        )
        .await;
    }
    let request = setup.payment_flow_request();

    let created = create_flow_config(&client, &token, &request).await;

    assert!(created.flow_config_id.starts_with("flow_cfg_"));
    assert_eq!(created.name, request.name);
    assert_eq!(created.description, request.description);
    assert_eq!(created.profile_id, profile_id);
    assert_eq!(created.anchor_rule_id, setup.payment_rule_id);
    assert_eq!(
        serde_json::to_value(&created.adjacency).unwrap(),
        serde_json::to_value(&request.adjacency).unwrap()
    );
    assert!(created.is_active);
    assert_eq!(created.created_at, created.last_modified_at);
    let response = get_flow_config(&client, &token, &created.flow_config_id).await;
    let fetched: GetFlowConfigResponse = client.expect_success(response).await;
    assert_eq!(
        serde_json::to_value(fetched).unwrap(),
        serde_json::to_value(created).unwrap()
    );
}

#[derive(Debug, Clone, Copy)]
enum InvalidAdjacency {
    AnchorRuleWithoutEntry,
    RuleListedTwice,
    RuleWithoutLinkConfigs,
    LinkConfigListedTwice,
    UnknownLinkConfig,
    LinkConfigUnderAnotherRule,
    Loop,
    UnreachableRule,
}

impl InvalidAdjacency {
    fn request_and_error(
        self,
        setup: &FlowSetup,
        loop_link_config_id: &str,
    ) -> (FlowConfigCreateRequest, u16, &'static str, String) {
        let payment = setup.payment_rule_id.as_str();
        let settlement = setup.settlement_rule_id.as_str();
        let bank = setup.bank_rule_id.as_str();
        let payment_link_config = setup.payment_link_config_id.as_str();
        let settlement_link_config = setup.settlement_link_config_id.as_str();
        let (request, status, code, message) = match self {
            Self::AnchorRuleWithoutEntry => (
                flow_config_request(payment, &[(settlement, &[settlement_link_config])]),
                400,
                "FC_2303",
                format!("Anchor rule {payment} must list at least one link config"),
            ),
            Self::RuleListedTwice => (
                flow_config_request(
                    payment,
                    &[
                        (payment, &[payment_link_config]),
                        (payment, &[payment_link_config]),
                    ],
                ),
                400,
                "FC_2303",
                format!("Rule {payment} is listed more than once"),
            ),
            Self::RuleWithoutLinkConfigs => (
                flow_config_request(
                    payment,
                    &[(payment, &[payment_link_config]), (settlement, &[])],
                ),
                400,
                "FC_2303",
                format!("Rule {settlement} must list at least one link config"),
            ),
            Self::LinkConfigListedTwice => (
                flow_config_request(
                    payment,
                    &[(payment, &[payment_link_config, payment_link_config])],
                ),
                400,
                "FC_2303",
                format!("Link config {payment_link_config} is listed more than once"),
            ),
            Self::UnknownLinkConfig => (
                flow_config_request(payment, &[(payment, &["link_config_unknown"])]),
                404,
                "FC_2302",
                "Link config not found: link_config_unknown".to_owned(),
            ),
            Self::LinkConfigUnderAnotherRule => (
                flow_config_request(settlement, &[(settlement, &[payment_link_config])]),
                400,
                "FC_2303",
                format!(
                    "Link config {payment_link_config} must be listed under its confirmation rule {payment}"
                ),
            ),
            Self::Loop => (
                flow_config_request(
                    payment,
                    &[
                        (payment, &[payment_link_config]),
                        (settlement, &[settlement_link_config]),
                        (bank, &[loop_link_config_id]),
                    ],
                ),
                400,
                "FC_2303",
                format!("Link configs form a loop through rule {payment}"),
            ),
            Self::UnreachableRule => (
                flow_config_request(
                    settlement,
                    &[
                        (settlement, &[settlement_link_config]),
                        (payment, &[payment_link_config]),
                    ],
                ),
                400,
                "FC_2303",
                format!("Rule {payment} can't be reached from the anchor rule {settlement}"),
            ),
        };
        let message = if status == 400 {
            format!("Invalid flow config: {message}")
        } else {
            message
        };
        (request, status, code, message)
    }
}

#[rstest]
#[case::anchor_rule_without_an_entry(InvalidAdjacency::AnchorRuleWithoutEntry)]
#[case::rule_listed_twice(InvalidAdjacency::RuleListedTwice)]
#[case::rule_without_link_configs(InvalidAdjacency::RuleWithoutLinkConfigs)]
#[case::link_config_listed_twice(InvalidAdjacency::LinkConfigListedTwice)]
#[case::unknown_link_config(InvalidAdjacency::UnknownLinkConfig)]
#[case::link_config_under_another_rule(InvalidAdjacency::LinkConfigUnderAnotherRule)]
#[case::loop_through_the_anchor_rule(InvalidAdjacency::Loop)]
#[case::rule_the_anchor_cannot_reach(InvalidAdjacency::UnreachableRule)]
#[actix_web::test]
async fn create_rejects_an_invalid_adjacency(#[case] invalid: InvalidAdjacency) {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("Flow merchant", "Flow profile").await;
    let setup = setup_flows(&client, &token, &merchant_id, &profile_id).await;
    let loop_link_config_id = create_config(
        &client,
        &token,
        &link_config_request(
            &setup.linking,
            "Loop linking",
            &setup.bank_rule_id,
            &setup.payment_rule_id,
            40,
        ),
    )
    .await;
    let (request, status, code, message) = invalid.request_and_error(&setup, &loop_link_config_id);

    let response = client
        .post("/flow_configs")
        .with_auth(&token)
        .json(&request)
        .send()
        .await;

    assert_error_message(response, status, code, &message).await;
    assert!(list_flow_configs(&client, &token, "/flow_configs")
        .await
        .is_empty());
}

#[derive(Debug, Clone, Copy)]
enum FlowRule {
    Payment,
    Settlement,
    Bank,
}

impl FlowRule {
    fn id(self, setup: &FlowSetup) -> &str {
        match self {
            Self::Payment => &setup.payment_rule_id,
            Self::Settlement => &setup.settlement_rule_id,
            Self::Bank => &setup.bank_rule_id,
        }
    }
}

#[rstest]
#[case::without_filters(None, None, &["Active flow", "Inactive flow", "Settlement flow"])]
#[case::active(Some(true), None, &["Active flow", "Settlement flow"])]
#[case::inactive(Some(false), None, &["Inactive flow"])]
#[case::payment_anchor(None, Some(FlowRule::Payment), &["Active flow", "Inactive flow"])]
#[case::settlement_anchor(None, Some(FlowRule::Settlement), &["Settlement flow"])]
#[case::rule_listed_only_in_the_adjacency(None, Some(FlowRule::Bank), &[])]
#[case::active_with_payment_anchor(Some(true), Some(FlowRule::Payment), &["Active flow"])]
#[actix_web::test]
async fn list_filters_by_activity_and_anchor_rule(
    #[case] is_active: Option<bool>,
    #[case] anchor: Option<FlowRule>,
    #[case] expected_names: &[&str],
) {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("Flow merchant", "Flow profile").await;
    let setup = setup_flows(&client, &token, &merchant_id, &profile_id).await;
    let settlement_flow_request = flow_config_request(
        &setup.settlement_rule_id,
        &[
            (
                &setup.settlement_rule_id,
                &[&setup.settlement_link_config_id],
            ),
            (&setup.bank_rule_id, &[&setup.bank_link_config_id]),
        ],
    );
    for (name, request, active) in [
        ("Active flow", setup.payment_flow_request(), true),
        ("Inactive flow", setup.payment_flow_request(), false),
        ("Settlement flow", settlement_flow_request, true),
    ] {
        let request = FlowConfigCreateRequest {
            name: name.to_owned(),
            ..request
        };
        let created = create_flow_config(&client, &token, &request).await;
        if !active {
            update_flow_config(
                &client,
                &token,
                &created.flow_config_id,
                &json!({"is_active": false}),
            )
            .await;
        }
    }
    let mut filters = Vec::new();
    if let Some(is_active) = is_active {
        filters.push(format!("is_active={is_active}"));
    }
    if let Some(anchor) = anchor {
        filters.push(format!("rule_id={}", anchor.id(&setup)));
    }
    let path = format!("/flow_configs?{}", filters.join("&"));

    let configs = list_flow_configs(&client, &token, &path).await;

    let names: Vec<&str> = configs.iter().map(|config| config.name.as_str()).collect();
    assert_eq!(names, expected_names);
}

#[rstest]
#[case::details(json!({"name": "Renamed flow", "description": "Renamed description"}))]
#[case::deactivation(json!({"is_active": false}))]
#[case::graph_fields_are_ignored(json!({"anchor_rule_id": "rule_other", "adjacency": []}))]
#[case::nothing(json!({}))]
#[actix_web::test]
async fn update_changes_only_details_and_activity(#[case] update: Value) {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("Flow merchant", "Flow profile").await;
    let setup = setup_flows(&client, &token, &merchant_id, &profile_id).await;
    let created = create_flow_config(&client, &token, &setup.payment_flow_request()).await;

    let updated = update_flow_config(&client, &token, &created.flow_config_id, &update).await;

    let updated_fields = ["name", "description", "is_active"];
    let mut expected = serde_json::to_value(&created).unwrap();
    for field in updated_fields {
        if let Some(value) = update.get(field) {
            expected[field] = value.clone();
        }
    }
    expected["last_modified_at"] = Value::Null;
    let mut actual = serde_json::to_value(&updated).unwrap();
    actual["last_modified_at"] = Value::Null;
    assert_eq!(actual, expected);
    if updated_fields
        .iter()
        .any(|field| update.get(field).is_some())
    {
        assert!(updated.last_modified_at > created.last_modified_at);
    } else {
        assert_eq!(updated.last_modified_at, created.last_modified_at);
    }
    let response = get_flow_config(&client, &token, &created.flow_config_id).await;
    let fetched: GetFlowConfigResponse = client.expect_success(response).await;
    assert_eq!(
        serde_json::to_value(fetched).unwrap(),
        serde_json::to_value(updated).unwrap()
    );
}

#[actix_web::test]
async fn flow_configs_are_scoped_to_their_profile() {
    let app = TestApp::new().await;
    let client = app.api_client();
    let (merchant_id, profile_id, token) = client.bootstrap("Flow merchant", "Flow profile").await;
    let setup = setup_flows(&client, &token, &merchant_id, &profile_id).await;
    let created = create_flow_config(&client, &token, &setup.payment_flow_request()).await;
    let (_, _, other_token) = client
        .bootstrap("Other flow merchant", "Other flow profile")
        .await;
    let not_found = format!("Flow config not found: {}", created.flow_config_id);

    let response = get_flow_config(&client, &other_token, &created.flow_config_id).await;
    assert_error_message(response, 404, "FC_2301", &not_found).await;
    let response = client
        .put(&format!("/flow_configs/{}", created.flow_config_id))
        .with_auth(&other_token)
        .json(&json!({"name": "Renamed by another profile"}))
        .send()
        .await;
    assert_error_message(response, 404, "FC_2301", &not_found).await;
    assert!(list_flow_configs(&client, &other_token, "/flow_configs")
        .await
        .is_empty());
    let response = client
        .post("/flow_configs")
        .with_auth(&other_token)
        .json(&setup.payment_flow_request())
        .send()
        .await;
    assert_error_message(
        response,
        404,
        "FC_2302",
        &format!("Link config not found: {}", setup.payment_link_config_id),
    )
    .await;
    let response = get_flow_config(&client, &token, "flow_cfg_unknown").await;
    assert_error_message(
        response,
        404,
        "FC_2301",
        "Flow config not found: flow_cfg_unknown",
    )
    .await;
    let response = get_flow_config(&client, &token, &created.flow_config_id).await;
    let fetched: GetFlowConfigResponse = client.expect_success(response).await;
    assert_eq!(
        serde_json::to_value(fetched).unwrap(),
        serde_json::to_value(created).unwrap()
    );
}

#[test]
fn flow_openapi_documents_routes_and_models() {
    let document = serde_json::to_value(recon::openapi::create_openapi()).unwrap();
    for (path, method) in [
        ("/flow_configs", "post"),
        ("/flow_configs", "get"),
        ("/flow_configs/{flow_config_id}", "get"),
        ("/flow_configs/{flow_config_id}", "put"),
        ("/flow_configs/{flow_config_id}/transaction_flows", "get"),
        ("/flow_processor/status", "get"),
        ("/flow_processor/status", "post"),
        ("/flow_processor/{entry_link_id}/enqueue", "post"),
        ("/flow_processor/{entry_link_id}/process", "post"),
        ("/entry_link/{entry_link_id}", "get"),
    ] {
        assert!(
            document["paths"][path][method].is_object(),
            "{method} {path}"
        );
    }
    let list_parameters: Vec<&str> = document["paths"]["/flow_configs"]["get"]["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|parameter| parameter["name"].as_str())
        .collect();
    assert_eq!(list_parameters, ["is_active", "rule_id"]);
    let status = &document["paths"]["/flow_processor/status"];
    for body in [
        &status["post"]["requestBody"],
        &status["get"]["responses"]["200"],
    ] {
        let reference = body["content"]["application/json"]["schema"]["$ref"]
            .as_str()
            .unwrap();
        let schema = document
            .pointer(reference.strip_prefix('#').unwrap())
            .unwrap();
        assert!(schema["properties"]["processing_mode"].is_object());
        assert!(schema["properties"]["max_active_lanes"].is_object());
    }
    for schema in [
        "FlowConfigCreateRequest",
        "FlowConfigUpdateRequest",
        "GetFlowConfigResponse",
        "RuleAdjacency",
        "GetTransactionFlowResponse",
        "FlowLaneResponse",
        "FlowTriggerResponse",
        "GetEntryLinkResponse",
    ] {
        assert!(
            document["components"]["schemas"][schema].is_object(),
            "{schema}"
        );
    }
}
