use serde::{Deserialize, Serialize};
use time::PrimitiveDateTime;
use utoipa::ToSchema;

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
pub struct FlowConfigCreateRequest {
    pub name: String,
    pub description: String,
    pub anchor_rule_id: String,
    pub adjacency: Vec<RuleAdjacency>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
pub struct RuleAdjacency {
    pub rule_id: String,
    pub link_config_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, ToSchema)]
pub struct FlowConfigUpdateRequest {
    pub name: Option<String>,
    pub description: Option<String>,
    pub is_active: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
pub struct GetFlowConfigResponse {
    pub flow_config_id: String,
    pub name: String,
    pub description: String,
    pub profile_id: String,
    pub anchor_rule_id: String,
    pub adjacency: Vec<RuleAdjacency>,
    pub is_active: bool,
    #[serde(with = "common_utils::custom_serde::iso8601")]
    pub created_at: PrimitiveDateTime,
    #[serde(with = "common_utils::custom_serde::iso8601")]
    pub last_modified_at: PrimitiveDateTime,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
pub struct GetTransactionFlowResponse {
    pub transaction_flow_id: String,
    pub profile_id: String,
    pub flow_config_id: String,
    pub anchor_transaction_id: String,
    pub transaction_ids: Vec<String>,
    #[serde(with = "common_utils::custom_serde::iso8601")]
    pub created_at: PrimitiveDateTime,
    #[serde(with = "common_utils::custom_serde::iso8601")]
    pub last_modified_at: PrimitiveDateTime,
}
