use common_types::flow::{FlowProcessingErrorType, FlowProcessingErrorTypeV1};

use crate::domain::flow_processor::FlowProcessingError;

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
