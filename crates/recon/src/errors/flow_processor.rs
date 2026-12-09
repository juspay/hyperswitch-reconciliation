use common_types::flow::status::DomainEntryLinkFlowStatus;
use error_stack::Report;
use thiserror::Error;

use api_models::errors::{ApiError, ApiErrorResponse as ApiErrorPayload};
use common_utils::errors::ErrorSwitchFrom;

use crate::types::ApplicationResponse;

#[derive(Debug, Clone, Error)]
pub enum FlowProcessorError {
    #[error("An internal error occurred")]
    InternalServerError,

    #[error("Entry link not found")]
    EntryLinkNotFound,

    #[error(
        "Invalid entry link flow status: {current_status:?}. Expected statuses: {expected_statuses:?}"
    )]
    InvalidEntryLinkFlowStatus {
        current_status: DomainEntryLinkFlowStatus,
        expected_statuses: Vec<DomainEntryLinkFlowStatus>,
    },
}

pub type FlowProcessorResult<T> = Result<T, Report<FlowProcessorError>>;
pub type FlowProcessorResponse<T> = Result<ApplicationResponse<T>, Report<FlowProcessorError>>;

impl ErrorSwitchFrom<FlowProcessorError> for ApiErrorPayload {
    fn switch_from(error: &FlowProcessorError) -> Self {
        match error {
            FlowProcessorError::InternalServerError => Self::InternalServerError(ApiError::new(
                "FP",
                2200,
                "An internal error occurred",
                None,
            )),
            FlowProcessorError::EntryLinkNotFound => {
                Self::NotFound(ApiError::new("FP", 2201, "Entry link not found", None))
            }
            FlowProcessorError::InvalidEntryLinkFlowStatus { .. } => {
                Self::BadRequest(ApiError::new("FP", 2202, error.to_string(), None))
            }
        }
    }
}
