use common_enums::FlowProcessorStatus;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FlowTriggerResponse {
    Success,
    Failure(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FlowProcessorStatusResponse {
    pub status: FlowProcessorStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FlowProcessorStatusRequest {
    pub status: FlowProcessorStatus,
}
