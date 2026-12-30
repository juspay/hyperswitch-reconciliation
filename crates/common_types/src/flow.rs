use std::collections::BTreeSet;

use common_enums::DieselEntryLinkFlowStatus;
use diesel::{deserialize::FromSqlRow, expression::AsExpression, sql_types::Jsonb};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use status::{DomainEntryLinkFlowStatus, EntryLinkFlowFailureData};

pub mod status;

#[derive(Debug, Clone)]
pub struct ListFlowEntryLinksFilters {
    pub flow_status: Option<Vec<DieselEntryLinkFlowStatus>>,
    pub link_config_id: Option<String>,
}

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

impl FlowConfigData {
    pub fn contains_link_config(&self, link_config_id: &str) -> bool {
        match self {
            Self::V1(config_data) => config_data
                .adjacency
                .iter()
                .flat_map(|rule_adjacency| &rule_adjacency.link_config_ids)
                .any(|listed_link_config_id| listed_link_config_id == link_config_id),
        }
    }

    pub fn link_config_ids(&self) -> Vec<String> {
        match self {
            Self::V1(config_data) => config_data
                .adjacency
                .iter()
                .flat_map(|rule_adjacency| &rule_adjacency.link_config_ids)
                .cloned()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
        }
    }

    pub fn link_config_ids_under_rule(&self, rule_id: &str) -> &[String] {
        match self {
            Self::V1(config_data) => config_data
                .adjacency
                .iter()
                .find(|rule_adjacency| rule_adjacency.rule_id == rule_id)
                .map(|rule_adjacency| rule_adjacency.link_config_ids.as_slice())
                .unwrap_or_default(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, IntoParams, ToSchema)]
pub struct ListFlowConfigsFilters {
    pub is_active: Option<bool>,
    pub rule_id: Option<String>,
}

#[derive(
    Clone, Debug, Deserialize, Serialize, ToSchema, AsExpression, FromSqlRow, PartialEq, Eq,
)]
#[diesel(sql_type = Jsonb)]
#[serde(tag = "data_version", rename_all = "snake_case")]
pub enum FlowPayload {
    V1(FlowPayloadV1),
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
pub struct FlowPayloadV1 {
    pub nodes: Vec<FlowNode>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
pub struct FlowNode {
    pub index: u16,
    pub logical_transaction_id: String,
}

#[derive(
    Clone, Debug, Deserialize, Serialize, ToSchema, AsExpression, FromSqlRow, PartialEq, Eq,
)]
#[diesel(sql_type = Jsonb)]
#[serde(tag = "data_version", rename_all = "snake_case")]
pub enum EntryLinkFlowData {
    V1(EntryLinkFlowDataV1),
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum EntryLinkFlowDataV1 {
    Pending,
    Processed,
    Void(FlowVoidData),
    Failed(FlowFailureData),
}

impl From<&EntryLinkFlowData> for DomainEntryLinkFlowStatus {
    fn from(data: &EntryLinkFlowData) -> Self {
        match data {
            EntryLinkFlowData::V1(data) => data.into(),
        }
    }
}

impl From<&EntryLinkFlowDataV1> for DomainEntryLinkFlowStatus {
    fn from(data: &EntryLinkFlowDataV1) -> Self {
        match data {
            EntryLinkFlowDataV1::Pending => Self::Pending,
            EntryLinkFlowDataV1::Processed => Self::Processed,
            EntryLinkFlowDataV1::Void(_) => Self::Void,
            EntryLinkFlowDataV1::Failed(FlowFailureData::V1(data)) => {
                let FlowProcessingErrorType::V1(error_type) = &data.error_type;
                Self::Failed(match error_type {
                    FlowProcessingErrorTypeV1::NoFlowConfigFound => {
                        EntryLinkFlowFailureData::NoFlowConfigFound
                    }
                    FlowProcessingErrorTypeV1::InternalError { .. }
                    | FlowProcessingErrorTypeV1::MaxFlowDepthExceeded => {
                        EntryLinkFlowFailureData::InternalError
                    }
                })
            }
        }
    }
}

impl From<&EntryLinkFlowData> for DieselEntryLinkFlowStatus {
    fn from(data: &EntryLinkFlowData) -> Self {
        DomainEntryLinkFlowStatus::from(data).into()
    }
}

common_utils::impl_to_sql_from_sql_json!(FlowConfigData);
common_utils::impl_to_sql_from_sql_json!(FlowPayload);
common_utils::impl_to_sql_from_sql_json!(EntryLinkFlowData);

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
#[serde(tag = "void_data_version", rename_all = "snake_case")]
pub enum FlowVoidData {
    V1(FlowVoidDataV1),
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
pub struct FlowVoidDataV1 {
    pub reason: Option<String>,
    pub modified_by: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
#[serde(tag = "failure_data_version", rename_all = "snake_case")]
pub enum FlowFailureData {
    V1(FlowFailureDataV1),
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
pub struct FlowFailureDataV1 {
    pub error_type: FlowProcessingErrorType,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
#[serde(tag = "error_type_version", rename_all = "snake_case")]
pub enum FlowProcessingErrorType {
    V1(FlowProcessingErrorTypeV1),
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, PartialEq, Eq)]
#[serde(tag = "error_type", rename_all = "snake_case")]
pub enum FlowProcessingErrorTypeV1 {
    NoFlowConfigFound,
    InternalError { message: String },
    MaxFlowDepthExceeded,
}
