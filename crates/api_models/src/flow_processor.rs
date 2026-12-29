use common_enums::FlowProcessorStatus;
use common_types::flow::status::EntryLinkFlowFailureData;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::lane_processor::{ProcessorStatusRequest, ProcessorStatusResponse};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FlowTriggerResponse {
    Success,
    Failure(String),
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct VoidFlowRequest {
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(tag = "status", content = "sub_status", rename_all = "snake_case")]
pub enum ApiEntryLinkFlowStatus {
    Pending,
    Processed,
    Void,
    Failed(EntryLinkFlowFailureData),
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ApiListFlowEntryLinksFilters {
    pub status: Option<Vec<ApiEntryLinkFlowStatus>>,
    pub link_config_id: Option<String>,
}

pub type FlowProcessorStatusRequest = ProcessorStatusRequest<FlowProcessorStatus>;

pub type FlowProcessorStatusResponse =
    ProcessorStatusResponse<FlowProcessorStatus, FlowLaneResponse>;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FlowLaneResponse {
    pub profile_id: String,
}
