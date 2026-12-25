use common_types::entry_linking::status::DomainEntryLinkingStatus;
use error_stack::Report;
use thiserror::Error;

use api_models::errors::{ApiError, ApiErrorResponse as ApiErrorPayload};
use common_utils::errors::ErrorSwitchFrom;

use crate::{
    domain::lane_processor::processor_settings::ProcessorSettingsError, types::ApplicationResponse,
};

#[derive(Debug, Clone, Error)]
pub enum LinkingProcessorError {
    #[error("An internal error occurred")]
    InternalServerError,

    #[error("Entry not found")]
    EntryNotFound,

    #[error(
        "Invalid entry linking status: {current_status:?}. Expected statuses: {expected_statuses:?}"
    )]
    InvalidEntryLinkingStatus {
        current_status: DomainEntryLinkingStatus,
        expected_statuses: Vec<DomainEntryLinkingStatus>,
    },

    #[error("Invalid processor settings: {reason}")]
    InvalidProcessorSettings { reason: String },
}

pub type LinkingProcessorResult<T> = Result<T, Report<LinkingProcessorError>>;
pub type LinkingProcessorResponse<T> =
    Result<ApplicationResponse<T>, Report<LinkingProcessorError>>;

impl ErrorSwitchFrom<ProcessorSettingsError> for LinkingProcessorError {
    fn switch_from(error: &ProcessorSettingsError) -> Self {
        match error {
            ProcessorSettingsError::TooManyActiveLanes => Self::InvalidProcessorSettings {
                reason: error.to_string(),
            },
            ProcessorSettingsError::ProcessorNotAlive
            | ProcessorSettingsError::StatusValueOutOfRange => Self::InternalServerError,
        }
    }
}

impl ErrorSwitchFrom<LinkingProcessorError> for ApiErrorPayload {
    fn switch_from(error: &LinkingProcessorError) -> Self {
        match error {
            LinkingProcessorError::InternalServerError => Self::InternalServerError(ApiError::new(
                "LP",
                2000,
                "An internal error occurred",
                None,
            )),
            LinkingProcessorError::EntryNotFound => {
                Self::NotFound(ApiError::new("LP", 2001, "Entry not found", None))
            }
            LinkingProcessorError::InvalidEntryLinkingStatus { .. } => {
                Self::BadRequest(ApiError::new("LP", 2002, error.to_string(), None))
            }
            LinkingProcessorError::InvalidProcessorSettings { .. } => {
                Self::BadRequest(ApiError::new("LP", 2003, error.to_string(), None))
            }
        }
    }
}
