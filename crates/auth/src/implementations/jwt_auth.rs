use actix_web::HttpRequest;
use common_types::permissions::Permission;
use common_utils::{auth::AuthContext, errors::ReportSwitchExt, id_type::MerchantId};
use error_stack::{Report, ResultExt};
use external_services::user::{
    interfaces::UserInterface, types::request::AuthorizeUserTokenRequest,
};
use jsonwebtoken::{decode, DecodingKey, Validation};
use masking::{PeekInterface, Secret};

use super::validate_merchant_and_profile;
use crate::{
    headers::{auth_headers, auth_prefixes, get_required_header_value},
    interfaces::{AuthState, AuthValidator},
    types::{AuthError, AuthResult, Claims},
};

/// Configurable JWT authentication validator
pub struct JwtAuth {
    merchant_id: Option<MerchantId>,
    profile_id: Option<String>,
    permission: Option<Permission>,
}

impl JwtAuth {
    /// Create basic JWT auth with permission (no additional field validation)
    pub fn basic(permission: Permission) -> Self {
        Self {
            merchant_id: None,
            profile_id: None,
            permission: Some(permission),
        }
    }

    /// Create JWT auth that validates merchant_id matches the provided value and checks the permission
    pub fn with_merchant(merchant_id: MerchantId, permission: Permission) -> Self {
        Self {
            merchant_id: Some(merchant_id),
            profile_id: None,
            permission: Some(permission),
        }
    }

    /// Create JWT auth that validates profile_id matches the provided value
    pub fn with_profile_without_permission(profile_id: String) -> Self {
        Self {
            merchant_id: None,
            profile_id: Some(profile_id),
            permission: None,
        }
    }

    /// Create JWT auth that validates profile_id matches the provided value and checks the permission
    pub fn with_profile(profile_id: String, permission: Permission) -> Self {
        Self {
            merchant_id: None,
            profile_id: Some(profile_id),
            permission: Some(permission),
        }
    }
}

impl AuthValidator for JwtAuth {
    type AuthData = AuthContext;

    async fn validate<S: AuthState>(
        &self,
        req: &HttpRequest,
        state: &S,
    ) -> AuthResult<Self::AuthData> {
        let token = get_required_header_value(auth_headers::AUTHORIZATION, req.headers())?
            .strip_prefix(auth_prefixes::BEARER_PREFIX)
            .ok_or_else(|| Report::new(AuthError::Unauthorized))?
            .to_string();

        let decoding_key = DecodingKey::from_secret(state.jwt_secret().peek().as_ref());
        let claims = decode::<Claims>(&token, &decoding_key, &Validation::default())
            .map(|data| data.claims)
            .change_context(AuthError::InvalidToken)?;

        let user_id = claims.user_id;
        let merchant_id = claims.merchant_id;
        let profile_id = claims.profile_id;

        if user_id.is_empty() {
            return Err(
                Report::new(AuthError::Unauthorized).attach("Missing user_id in JWT claims")
            );
        }

        if let Some(expected_merchant_id) = &self.merchant_id {
            if merchant_id != *expected_merchant_id {
                return Err(Report::new(AuthError::Unauthorized));
            }
        }

        if let Some(expected_profile_id) = &self.profile_id {
            if profile_id != *expected_profile_id {
                return Err(Report::new(AuthError::Unauthorized));
            }
        }

        validate_merchant_and_profile(state, &merchant_id, &profile_id).await?;

        if let Some(permission) = self.permission {
            state
                .user_client()
                .authorize_user_token(
                    merchant_id.clone(),
                    profile_id.clone(),
                    AuthorizeUserTokenRequest {
                        token: Secret::new(token),
                        permission,
                    },
                )
                .await
                .switch()?;
        }

        Ok(AuthContext {
            user_id: Some(user_id),
            merchant_id,
            profile_id,
        })
    }
}
