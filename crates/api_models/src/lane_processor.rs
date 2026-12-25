use std::num::{NonZeroU16, NonZeroU32};

use common_enums::ProcessorMode;
use serde::{Deserialize, Serialize};
use time::PrimitiveDateTime;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProcessorStatusResponse<Status, LaneKey> {
    pub status: Status,
    pub processing_mode: ProcessorMode,
    pub max_active_lanes: u16,
    pub idle_poll_interval_ms: u64,
    pub discovery_interval_ms: u64,
    pub min_discovery_gap_ms: u64,
    pub lane_turn_budget_ms: u64,
    pub activity: ProcessorActivityResponse<LaneKey>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProcessorActivityResponse<LaneKey> {
    pub lanes_being_worked: Vec<ProcessorLaneResponse<LaneKey>>,
    pub lanes_waiting: u64,
    #[schema(value_type = Option<String>, example = "2024-01-01T00:00:00Z")]
    #[serde(with = "common_utils::custom_serde::iso8601::option")]
    pub last_discovery_at: Option<PrimitiveDateTime>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProcessorLaneResponse<LaneKey> {
    pub keys: Vec<LaneKey>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ProcessorStatusRequest<Status> {
    pub status: Option<Status>,
    pub processing_mode: Option<ProcessorMode>,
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
