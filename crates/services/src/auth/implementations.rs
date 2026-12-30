pub mod admin_api_auth;
pub mod api_key_auth;
pub mod internal_api_key_auth;
pub mod jwt_auth;
pub mod jwt_or_api_key;
pub mod no_auth;

use common_utils::id_type::MerchantId;
use error_stack::Report;

use super::{
    interfaces::AuthState,
    types::{AuthError, AuthResult},
};

async fn validate_merchant_and_profile<S: AuthState>(
    state: &S,
    merchant_id: &MerchantId,
    profile_id: &str,
) -> AuthResult<()> {
    state.find_merchant_account_by_id(merchant_id).await?;

    let business_profile = state.find_business_profile_by_id(profile_id).await?;

    if business_profile.merchant_id != *merchant_id {
        return Err(Report::new(AuthError::Unauthorized));
    }

    Ok(())
}
