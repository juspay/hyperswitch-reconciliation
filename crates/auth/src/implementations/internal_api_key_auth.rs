use actix_web::HttpRequest;
use error_stack::Report;
use masking::PeekInterface;

use crate::{
    headers::{auth_headers, get_required_header_value},
    interfaces::{AuthState, AuthValidator},
    types::{AuthError, AuthResult},
};

#[derive(Debug, Default)]
pub struct InternalApiKeyAuth;

impl AuthValidator for InternalApiKeyAuth {
    type AuthData = ();

    async fn validate<S: AuthState>(
        &self,
        req: &HttpRequest,
        state: &S,
    ) -> AuthResult<Self::AuthData> {
        let request_internal_api_key =
            get_required_header_value(auth_headers::X_INTERNAL_API_KEY, req.headers())?;
        let internal_api_key = state.internal_api_key();

        if request_internal_api_key != internal_api_key.peek() {
            Err(Report::new(AuthError::Unauthorized).attach("Internal API key auth failure"))?;
        }

        Ok(())
    }
}
