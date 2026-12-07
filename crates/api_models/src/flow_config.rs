use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use time::PrimitiveDateTime;
use utoipa::ToSchema;

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
pub struct FlowConfigCreateRequest {
    pub name: String,
    pub description: String,
    pub anchor_rule_id: String,
    pub adjacency: HashMap<String, Vec<String>>,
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
    pub adjacency: HashMap<String, Vec<String>>,
    pub is_active: bool,
    #[serde(with = "common_utils::custom_serde::iso8601")]
    pub created_at: PrimitiveDateTime,
    #[serde(with = "common_utils::custom_serde::iso8601")]
    pub last_modified_at: PrimitiveDateTime,
}
