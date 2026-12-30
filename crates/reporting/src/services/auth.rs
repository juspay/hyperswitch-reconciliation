use actix_web::{http::header, HttpRequest};
use common_types::permissions::Permission;
use common_utils::{auth::AuthContext, errors::ReportSwitchExt, id_type::MerchantId};
use error_stack::{Report, ResultExt};
use external_services::user::{
    interfaces::UserInterface, types::request::AuthorizeUserTokenRequest,
};
use jsonwebtoken::{decode, DecodingKey, Validation};
use masking::{PeekInterface, Secret};
use serde::{Deserialize, Serialize};
use storage_impl::{
    business_profile::BusinessProfileReadInterface, merchant_account::MerchantAccountReadInterface,
};

use crate::{
    errors::{conversions::StorageErrorExt, ReportingAppError},
    routes::AppState,
};

type Result<T, E> = core::result::Result<T, Report<E>>;

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub user_id: String,
    pub merchant_id: MerchantId,
    pub profile_id: String,
    pub exp: u64,
}

pub fn extract_token_from_header(req: &HttpRequest) -> Option<String> {
    req.headers()
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(|token| token.to_string())
}

pub trait AuthValidator {
    type AuthData: Send;

    async fn validate(
        &self,
        req: &HttpRequest,
        state: AppState,
    ) -> Result<Self::AuthData, ReportingAppError>;
}

pub struct NoAuth;

impl AuthValidator for NoAuth {
    type AuthData = ();

    async fn validate(
        &self,
        _req: &HttpRequest,
        _state: AppState,
    ) -> Result<Self::AuthData, ReportingAppError> {
        Ok(())
    }
}

pub struct JwtAuth {
    permission: Permission,
}

impl JwtAuth {
    pub fn basic(permission: Permission) -> Self {
        Self { permission }
    }
}

impl AuthValidator for JwtAuth {
    type AuthData = AuthContext;

    async fn validate(
        &self,
        req: &HttpRequest,
        state: AppState,
    ) -> Result<Self::AuthData, ReportingAppError> {
        let token = extract_token_from_header(req)
            .ok_or_else(|| Report::new(ReportingAppError::Unauthorized))?;
        let decoding_key =
            DecodingKey::from_secret(state.config.auth.get_inner().jwt_secret.peek().as_ref());
        let claims = decode::<Claims>(&token, &decoding_key, &Validation::default())
            .map(|data| data.claims)
            .change_context(ReportingAppError::InvalidToken)?;

        let user_id = claims.user_id;
        let merchant_id = claims.merchant_id;
        let profile_id = claims.profile_id;
        if user_id.is_empty() {
            return Err(Report::new(ReportingAppError::Unauthorized)
                .attach("Missing user_id in JWT claims"));
        }

        validate_merchant_and_profile(&state, &merchant_id, &profile_id).await?;
        state
            .user_client
            .authorize_user_token(
                merchant_id.clone(),
                profile_id.clone(),
                AuthorizeUserTokenRequest {
                    token: Secret::new(token),
                    permission: self.permission,
                },
            )
            .await
            .switch()?;

        Ok(AuthContext {
            user_id: Some(user_id),
            merchant_id,
            profile_id,
        })
    }
}

async fn validate_merchant_and_profile(
    state: &AppState,
    merchant_id: &MerchantId,
    profile_id: &str,
) -> Result<(), ReportingAppError> {
    state
        .store
        .find_merchant_account_by_id(merchant_id)
        .await
        .to_not_found_response(|| ReportingAppError::Unauthorized)?;

    let business_profile = state
        .store
        .find_business_profile_by_id(profile_id)
        .await
        .to_not_found_response(|| ReportingAppError::Unauthorized)?;

    if business_profile.merchant_id != *merchant_id {
        return Err(Report::new(ReportingAppError::Unauthorized));
    }

    Ok(())
}
