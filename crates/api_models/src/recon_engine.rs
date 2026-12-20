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

/// What the processor is doing in `lanes` mode, as of its last step. Empty in `global` mode.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProcessorActivityResponse {
    pub lanes_being_worked: Vec<ProcessorLaneResponse>,
    pub lanes_waiting: u64,
    #[schema(value_type = Option<String>, example = "2024-01-01T00:00:00Z")]
    #[serde(with = "common_utils::custom_serde::iso8601::option")]
    pub last_discovery_at: Option<PrimitiveDateTime>,
}

/// A lane: the accounts whose pending entries are processed one at a time.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProcessorLaneResponse {
    pub keys: Vec<ProcessorLaneKeyResponse>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProcessorLaneKeyResponse {
    pub account_id: String,
    pub processing_mode: StagingEntryProcessingMode,
}

/// The most lanes the processor will work at the same time.
pub const MAX_ACTIVE_LANES: u16 = 64;

/// Only the fields that are present are changed. All of them are held in memory and
/// return to their defaults when the application restarts.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ProcessorStatusRequest {
    pub status: Option<ReconProcessorStatus>,
    pub processing_mode: Option<ReconProcessingMode>,
    /// How many lanes are processed at the same time in `lanes` mode.
    #[schema(value_type = Option<u16>, minimum = 1, maximum = 64)]
    pub max_active_lanes: Option<NonZeroU16>,
    /// `global` mode: pause after finding nothing pending.
    #[schema(value_type = Option<u32>, minimum = 1)]
    pub idle_poll_interval_ms: Option<NonZeroU32>,
    /// `lanes` mode: lanes that newly have pending entries are noticed at least this often.
    #[schema(value_type = Option<u32>, minimum = 1)]
    pub discovery_interval_ms: Option<NonZeroU32>,
    /// `lanes` mode: shortest pause between discoveries when a slot is free and no lane is waiting.
    #[schema(value_type = Option<u32>, minimum = 1)]
    pub min_discovery_gap_ms: Option<NonZeroU32>,
    /// `lanes` mode: how long a lane works before it lets a waiting lane have its slot.
    #[schema(value_type = Option<u32>, minimum = 1)]
    pub lane_turn_budget_ms: Option<NonZeroU32>,
}
