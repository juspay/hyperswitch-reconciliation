use common_enums::{ReconProcessorStatus, StagingEntryProcessingMode};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{
    lane_processor::{ProcessorStatusRequest, ProcessorStatusResponse},
    transaction::GetTransactionResponse,
};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReconTriggerResponse {
    Success(Box<GetTransactionResponse>),
    Failure(String),
}

pub type ReconProcessorStatusRequest = ProcessorStatusRequest<ReconProcessorStatus>;

pub type ReconProcessorStatusResponse =
    ProcessorStatusResponse<ReconProcessorStatus, ReconLaneResponse>;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReconLaneResponse {
    pub keys: Vec<ReconLaneKeyResponse>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReconLaneKeyResponse {
    pub account_id: String,
    pub processing_mode: StagingEntryProcessingMode,
}
