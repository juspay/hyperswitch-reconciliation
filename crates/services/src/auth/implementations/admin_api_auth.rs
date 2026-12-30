use actix_web::HttpRequest;
use error_stack::Report;
use masking::PeekInterface;

use crate::auth::{
    headers::get_authorization_header,
    interfaces::{AuthState, AuthValidator},
    types::{AuthError, AuthResult},
};

const ADMIN_API_KEY_PREFIX: &str = "admin-api-key=";

#[derive(Debug, Default)]
pub struct AdminApiAuth;

impl AuthValidator for AdminApiAuth {
    type AuthData = ();

    async fn validate<S: AuthState>(
        &self,
        req: &HttpRequest,
        state: &S,
    ) -> AuthResult<Self::AuthData> {
        let request_admin_api_key = get_authorization_header(req.headers())?
            .strip_prefix(ADMIN_API_KEY_PREFIX)
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .ok_or_else(|| {
                Report::new(AuthError::Unauthorized).attach("Unable to parse admin_api_key")
            })?;
        let admin_api_key = state.admin_api_key();

        if request_admin_api_key != admin_api_key.peek() {
            Err(Report::new(AuthError::Unauthorized).attach("Admin Auth Failure"))?;
        }

        Ok(())
    }
}
