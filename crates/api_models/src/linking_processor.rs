use common_enums::LinkingProcessorStatus;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::lane_processor::{ProcessorStatusRequest, ProcessorStatusResponse};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LinkingTriggerResponse {
    Success,
    Failure(String),
}

pub type LinkingProcessorStatusRequest = ProcessorStatusRequest<LinkingProcessorStatus>;

pub type LinkingProcessorStatusResponse =
    ProcessorStatusResponse<LinkingProcessorStatus, LinkingLaneResponse>;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LinkingLaneResponse {
    pub account_id: String,
}
