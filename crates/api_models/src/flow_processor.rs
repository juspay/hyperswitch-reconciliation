use common_enums::FlowProcessorStatus;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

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
    pub status: Option<FlowProcessorStatus>,
    pub flow_status_context: Option<FlowStatusContext>,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FlowProcessorStatusUpdateResponse {
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, IntoParams)]
pub struct FlowProcessorStatusUpdateQuery {
    #[param(example = 5000)]
    pub limit: Option<u16>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FlowStatusContext {
    NoFlowConfigFound,
}
