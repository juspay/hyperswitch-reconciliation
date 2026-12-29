use api_models::flow_processor::FlowLaneResponse;
use common_enums::FlowProcessorStatus;
use common_types::flow::{FlowProcessingErrorType, FlowProcessingErrorTypeV1};

use crate::domain::{
    flow_processor::{lanes::FlowLane, FlowProcessingError},
    lane_processor::processor_settings::ProcessorStatus,
};

impl From<FlowProcessorStatus> for ProcessorStatus {
    fn from(status: FlowProcessorStatus) -> Self {
        match status {
            FlowProcessorStatus::Running => Self::Running,
            FlowProcessorStatus::Stopped => Self::Stopped,
        }
    }
}

impl From<ProcessorStatus> for FlowProcessorStatus {
    fn from(status: ProcessorStatus) -> Self {
        match status {
            ProcessorStatus::Running => Self::Running,
            ProcessorStatus::Stopped => Self::Stopped,
        }
    }
}

impl From<FlowLane> for FlowLaneResponse {
    fn from(lane: FlowLane) -> Self {
        Self {
            profile_id: lane.profile_id,
        }
    }
}

impl From<FlowProcessingError> for FlowProcessingErrorType {
    fn from(error: FlowProcessingError) -> Self {
        Self::V1(match error {
            FlowProcessingError::InternalError(message) => {
                FlowProcessingErrorTypeV1::InternalError { message }
            }
            FlowProcessingError::DatabaseError => FlowProcessingErrorTypeV1::InternalError {
                message: error.to_string(),
            },
            FlowProcessingError::NoFlowConfigFound => FlowProcessingErrorTypeV1::NoFlowConfigFound,
            FlowProcessingError::MaxFlowDepthExceeded => {
                FlowProcessingErrorTypeV1::MaxFlowDepthExceeded
            }
        })
    }
}

#[macro_export]
macro_rules! process_flow_or_fail {
    ($operation:expr, $state:expr, $entry_link:expr) => {
        match $operation.await {
            Ok(value) => value,
            Err(processing_error) => {
                let reason = $crate::domain::flow_processor::process_flow_error_context(
                    $state,
                    processing_error,
                    $entry_link,
                )
                .await?;
                return Ok(::api_models::flow_processor::FlowTriggerResponse::Failure(
                    reason,
                ));
            }
        }
    };
}
