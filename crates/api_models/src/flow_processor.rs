use common_enums::FlowProcessorStatus;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::lane_processor::{ProcessorStatusRequest, ProcessorStatusResponse};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FlowTriggerResponse {
    Success,
    Failure(String),
}

pub type FlowProcessorStatusRequest = ProcessorStatusRequest<FlowProcessorStatus>;

pub type FlowProcessorStatusResponse =
    ProcessorStatusResponse<FlowProcessorStatus, FlowLaneResponse>;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FlowLaneResponse {
    pub profile_id: String,
}
