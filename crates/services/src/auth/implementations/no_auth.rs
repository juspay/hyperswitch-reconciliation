use crate::auth::{
    interfaces::{AuthState, AuthValidator},
    types::AuthResult,
};
use actix_web::HttpRequest;

/// No authentication required - returns unit type
pub struct NoAuth;

impl AuthValidator for NoAuth {
    type AuthData = ();

    async fn validate<S: AuthState>(
        &self,
        _req: &HttpRequest,
        _state: &S,
    ) -> AuthResult<Self::AuthData> {
        Ok(())
    }
}
