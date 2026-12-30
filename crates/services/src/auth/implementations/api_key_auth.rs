use actix_web::HttpRequest;
use common_utils::{api_key::PlaintextApiKey, auth::AuthContext, date_time};
use error_stack::{Report, ResultExt};

use super::validate_merchant_and_profile;
use crate::auth::{
    headers::{auth_headers, get_authorization_header, get_header_value_by_key},
    interfaces::{AuthState, AuthValidator},
    option_ext::OptionExt,
    types::{AuthError, AuthResult},
};

const API_KEY_PREFIX: &str = "api-key=";

/// Every failure is the same `Unauthorized`. Logged reasons may carry the key `id`, never a header
/// value.
pub struct ApiKeyAuth;

impl AuthValidator for ApiKeyAuth {
    type AuthData = AuthContext;

    async fn validate<S: AuthState>(
        &self,
        req: &HttpRequest,
        state: &S,
    ) -> AuthResult<Self::AuthData> {
        let request_api_key = get_authorization_header(req.headers())?
            .strip_prefix(API_KEY_PREFIX)
            .filter(|key| !key.trim().is_empty())
            .ok_or_else(|| {
                Report::new(AuthError::Unauthorized).attach("Unable to parse api_key")
            })?;
        let hashed_api_key =
            PlaintextApiKey::from_request(request_api_key).hash(state.api_key_hash_key());

        let api_key = state
            .find_active_api_key_by_hash(hashed_api_key.peek())
            .await?;
        let key_id = &api_key.id;

        // No `expires_at` means the key never expires.
        if api_key
            .expires_at
            .is_some_and(|expires_at| expires_at <= date_time::now())
        {
            return Err(Report::new(AuthError::Unauthorized)
                .attach(format!("API key {key_id} has expired")));
        }

        let profile_id = get_header_value_by_key(auth_headers::X_PROFILE_ID.into(), req.headers())
            .change_context(AuthError::Unauthorized)?
            .get_required_value(auth_headers::X_PROFILE_ID)?
            .to_string();

        validate_merchant_and_profile(state, &api_key.merchant_id, &profile_id)
            .await
            .attach_with(|| format!("API key {key_id} used with an invalid profile"))?;

        Ok(AuthContext {
            user_id: None,
            merchant_id: api_key.merchant_id,
            profile_id,
        })
    }
}
