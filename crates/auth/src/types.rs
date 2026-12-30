use common_utils::{errors::ErrorSwitchFrom, id_type::MerchantId};
use error_stack::Report;
use serde::{Deserialize, Serialize};
use time::PrimitiveDateTime;

use external_services::user::types::error::UserClientError;

#[derive(Debug, Clone, thiserror::Error)]
pub enum AuthError {
    #[error("An unexpected error occurred. Please try again later.")]
    InternalServerError,
    #[error("Authentication required")]
    Unauthorized,
    #[error("Invalid or expired token")]
    InvalidToken,
    #[error("Not authorized to access this resource")]
    Forbidden,
}

pub type AuthResult<T> = Result<T, Report<AuthError>>;

impl ErrorSwitchFrom<UserClientError> for AuthError {
    fn switch_from(error: &UserClientError) -> Self {
        match error {
            UserClientError::Unauthorized => Self::InvalidToken,
            UserClientError::Forbidden => Self::Forbidden,
            UserClientError::InternalServerError => Self::InternalServerError,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub user_id: String,
    pub merchant_id: MerchantId,
    pub profile_id: String,
    pub exp: u64,
}

#[derive(Debug, Clone)]
pub struct AuthBusinessProfile {
    pub merchant_id: MerchantId,
}

#[derive(Debug, Clone)]
pub struct AuthApiKey {
    pub id: String,
    pub merchant_id: MerchantId,
    pub expires_at: Option<PrimitiveDateTime>,
}
