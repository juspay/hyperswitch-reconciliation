use common_enums::LinkingProcessorStatus;
use common_types::entry_linking::status::EntryLinkingFailureData;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::lane_processor::{ProcessorStatusRequest, ProcessorStatusResponse};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LinkingTriggerResponse {
    Success,
    Failure(String),
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct VoidLinkingRequest {
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(tag = "status", content = "sub_status", rename_all = "snake_case")]
pub enum ApiEntryLinkingStatus {
    Pending,
    Processed,
    Void,
    Failed(EntryLinkingFailureData),
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ApiListLinkingEntriesFilters {
    pub status: Option<Vec<ApiEntryLinkingStatus>>,
    pub account_id: Option<String>,
}

pub type LinkingProcessorStatusRequest = ProcessorStatusRequest<LinkingProcessorStatus>;

pub type LinkingProcessorStatusResponse =
    ProcessorStatusResponse<LinkingProcessorStatus, LinkingLaneResponse>;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LinkingLaneResponse {
    pub account_id: String,
}
