use std::num::{NonZeroU16, NonZeroU32};

use common_enums::{ReconProcessingMode, ReconProcessorStatus, StagingEntryProcessingMode};
use serde::{Deserialize, Serialize};
use time::PrimitiveDateTime;
use utoipa::ToSchema;

use crate::transaction::GetTransactionResponse;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReconTriggerResponse {
    Success(Box<GetTransactionResponse>),
    Failure(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProcessorStatusResponse {
    pub status: ReconProcessorStatus,
    pub processing_mode: ReconProcessingMode,
    pub max_active_lanes: u16,
    pub idle_poll_interval_ms: u64,
    pub discovery_interval_ms: u64,
    pub min_discovery_gap_ms: u64,
    pub lane_turn_budget_ms: u64,
    pub activity: ProcessorActivityResponse,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProcessorActivityResponse {
    pub lanes_being_worked: Vec<ProcessorLaneResponse>,
    pub lanes_waiting: u64,
    #[schema(value_type = Option<String>, example = "2024-01-01T00:00:00Z")]
    #[serde(with = "common_utils::custom_serde::iso8601::option")]
    pub last_discovery_at: Option<PrimitiveDateTime>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProcessorLaneResponse {
    pub keys: Vec<ProcessorLaneKeyResponse>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProcessorLaneKeyResponse {
    pub account_id: String,
    pub processing_mode: StagingEntryProcessingMode,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ProcessorStatusRequest {
    pub status: Option<ReconProcessorStatus>,
    pub processing_mode: Option<ReconProcessingMode>,
    #[schema(value_type = Option<u16>, minimum = 1)]
    pub max_active_lanes: Option<NonZeroU16>,
    #[schema(value_type = Option<u32>, minimum = 1)]
    pub idle_poll_interval_ms: Option<NonZeroU32>,
    #[schema(value_type = Option<u32>, minimum = 1)]
    pub discovery_interval_ms: Option<NonZeroU32>,
    #[schema(value_type = Option<u32>, minimum = 1)]
    pub min_discovery_gap_ms: Option<NonZeroU32>,
    #[schema(value_type = Option<u32>, minimum = 1)]
    pub lane_turn_budget_ms: Option<NonZeroU32>,
}
