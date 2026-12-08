use diesel::{deserialize::FromSqlRow, expression::AsExpression, sql_types::Jsonb};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(
    Clone, Debug, Deserialize, Serialize, ToSchema, AsExpression, FromSqlRow, PartialEq, Eq,
)]
#[diesel(sql_type = Jsonb)]
#[serde(tag = "data_version", rename_all = "snake_case")]
pub enum FlowConfigData {
    V1(FlowConfigDataV1),
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
pub struct FlowConfigDataV1 {
    pub adjacency: Vec<RuleAdjacency>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
pub struct RuleAdjacency {
    pub rule_id: String,
    pub link_config_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, IntoParams, ToSchema)]
pub struct ListFlowConfigsFilters {
    pub is_active: Option<bool>,
}

common_utils::impl_to_sql_from_sql_json!(FlowConfigData);
