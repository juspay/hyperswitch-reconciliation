use api_models::errors::{ApiError, ApiErrorResponse as ApiErrorPayload};
use common_utils::errors::ErrorSwitchFrom;
use error_stack::Report;
use thiserror::Error;

use crate::types::ApplicationResponse;

#[derive(Debug, Clone, Error)]
pub enum EntryLinkError {
    #[error("An internal error occurred")]
    InternalServerError,
    #[error("Entry link not found: {entry_link_id}")]
    EntryLinkNotFound { entry_link_id: String },
}

pub type EntryLinkResult<T> = Result<T, Report<EntryLinkError>>;
pub type EntryLinkResponse<T> = Result<ApplicationResponse<T>, Report<EntryLinkError>>;

impl ErrorSwitchFrom<EntryLinkError> for ApiErrorPayload {
    fn switch_from(error: &EntryLinkError) -> Self {
        match error {
            EntryLinkError::InternalServerError => {
                Self::InternalServerError(ApiError::new("EL", 2400, "Internal server error", None))
            }
            EntryLinkError::EntryLinkNotFound { .. } => {
                Self::NotFound(ApiError::new("EL", 2401, error.to_string(), None))
            }
        }
    }
}
