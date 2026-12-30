use actix_web::HttpRequest;
use common_types::permissions::Permission;
use common_utils::auth::AuthContext;

use super::{api_key_auth::ApiKeyAuth, jwt_auth::JwtAuth};
use crate::{
    headers::{auth_headers, auth_prefixes, get_required_header_value},
    interfaces::{AuthState, AuthValidator},
    types::AuthResult,
};

/// Picks the validator by the `Authorization` scheme: `Bearer` is a JWT, anything else must be an
/// API key. There is no fallback from one to the other.
pub struct JwtOrApiKey {
    jwt: JwtAuth,
    api_key: ApiKeyAuth,
}

impl JwtOrApiKey {
    pub fn new(permission: Permission) -> Self {
        Self {
            jwt: JwtAuth::basic(permission),
            api_key: ApiKeyAuth,
        }
    }
}

impl AuthValidator for JwtOrApiKey {
    type AuthData = AuthContext;

    async fn validate<S: AuthState>(
        &self,
        req: &HttpRequest,
        state: &S,
    ) -> AuthResult<Self::AuthData> {
        let authorization =
            get_required_header_value(auth_headers::AUTHORIZATION, req.headers())?.trim();

        if authorization.starts_with(auth_prefixes::BEARER_PREFIX) {
            self.jwt.validate(req, state).await
        } else {
            self.api_key.validate(req, state).await
        }
    }
}
