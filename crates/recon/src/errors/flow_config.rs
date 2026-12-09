use api_models::errors::{ApiError, ApiErrorResponse as ApiErrorPayload};
use common_utils::errors::ErrorSwitchFrom;
use error_stack::Report;
use thiserror::Error;

use crate::types::ApplicationResponse;

#[derive(Debug, Clone, Error)]
pub enum FlowConfigError {
    #[error("An internal error occurred")]
    InternalServerError,
    #[error("Flow config not found: {flow_config_id}")]
    FlowConfigNotFound { flow_config_id: String },
    #[error("Link config not found: {link_config_id}")]
    LinkConfigNotFound { link_config_id: String },
    #[error("Invalid flow config: {message}")]
    InvalidFlowConfig { message: String },
}

pub type FlowConfigResult<T> = Result<T, Report<FlowConfigError>>;
pub type FlowConfigResponse<T> = Result<ApplicationResponse<T>, Report<FlowConfigError>>;

impl ErrorSwitchFrom<FlowConfigError> for ApiErrorPayload {
    fn switch_from(error: &FlowConfigError) -> Self {
        match error {
            FlowConfigError::InternalServerError => {
                Self::InternalServerError(ApiError::new("FC", 2300, "Internal server error", None))
            }
            FlowConfigError::FlowConfigNotFound { .. } => {
                Self::NotFound(ApiError::new("FC", 2301, error.to_string(), None))
            }
            FlowConfigError::LinkConfigNotFound { .. } => {
                Self::NotFound(ApiError::new("FC", 2302, error.to_string(), None))
            }
            FlowConfigError::InvalidFlowConfig { .. } => {
                Self::BadRequest(ApiError::new("FC", 2303, error.to_string(), None))
            }
        }
    }
}
