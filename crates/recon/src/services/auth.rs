use std::marker::PhantomData;

use actix_web::{http::header::HeaderMap, HttpRequest};
use common_types::permissions::Permission;
use common_utils::{
    api_key::PlaintextApiKey,
    auth::{AuthContext, Principal},
    date_time,
    errors::ReportSwitchExt,
    id_type::MerchantId,
};
use error_stack::{Report, ResultExt};
use external_services::user::{
    interfaces::UserInterface, types::request::AuthorizeUserTokenRequest,
};
use http::header;
use jsonwebtoken::{decode, DecodingKey, Validation};
use masking::{PeekInterface, Secret};
use serde::{Deserialize, Serialize};
use storage_impl::{
    api_key::ApiKeyReadInterface, business_profile::BusinessProfileReadInterface,
    merchant_account::MerchantAccountReadInterface,
};

use super::option_ext::OptionExt;

use crate::{
    errors::{conversions::StorageErrorExt, ReconAppError},
    routes::AppState,
};

type Result<T, E> = core::result::Result<T, Report<E>>;

pub mod auth_headers {
    pub const X_INTERNAL_API_KEY: &str = "x-internal-api-key";
    pub const X_PROFILE_ID: &str = "x-profile-id";
}

const BEARER_PREFIX: &str = "Bearer ";
const API_KEY_PREFIX: &str = "api-key=";
const ADMIN_API_KEY_PREFIX: &str = "admin-api-key=";

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub user_id: String,
    pub merchant_id: MerchantId,
    pub profile_id: String,
    pub exp: u64,
}

/// Trait for different authentication validators
pub trait AuthValidator {
    type AuthData: Send;

    async fn validate(
        &self,
        req: &HttpRequest,
        state: AppState,
    ) -> Result<Self::AuthData, ReconAppError>;
}

/// No authentication required - returns unit type
pub struct NoAuth;

impl AuthValidator for NoAuth {
    type AuthData = ();

    async fn validate(
        &self,
        _req: &HttpRequest,
        _state: AppState,
    ) -> Result<Self::AuthData, ReconAppError> {
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct AdminApiAuth;

impl AuthValidator for AdminApiAuth {
    type AuthData = ();

    async fn validate(
        &self,
        req: &HttpRequest,
        state: AppState,
    ) -> Result<Self::AuthData, ReconAppError> {
        let request_admin_api_key = get_authorization_header(req.headers())?
            .strip_prefix(ADMIN_API_KEY_PREFIX)
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .ok_or_else(|| {
                Report::new(ReconAppError::Unauthorized).attach("Unable to parse admin_api_key")
            })?;
        let admin_api_key = &state.config.auth.get_inner().admin_api_key;

        if request_admin_api_key != admin_api_key.peek() {
            Err(Report::new(ReconAppError::Unauthorized).attach("Admin Auth Failure"))?;
        }

        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct InternalApiKeyAuth;

impl AuthValidator for InternalApiKeyAuth {
    type AuthData = ();

    async fn validate(
        &self,
        req: &HttpRequest,
        state: AppState,
    ) -> Result<Self::AuthData, ReconAppError> {
        let request_internal_api_key =
            get_internal_api_key(req.headers()).change_context(ReconAppError::Unauthorized)?;
        let internal_api_key = &state.config.auth.get_inner().internal_api_key;

        if request_internal_api_key != internal_api_key.peek() {
            Err(Report::new(ReconAppError::Unauthorized).attach("Internal API key auth failure"))?;
        }

        Ok(())
    }
}

#[derive(Debug)]
pub enum ResourceId {
    Merchant(MerchantId),
    Profile(String),
}

#[derive(Debug)]
pub struct Dashboard;

#[derive(Debug)]
pub struct ApiKey;

#[derive(Debug)]
pub struct NeedsPermission;

#[derive(Debug)]
pub struct Ready;

#[derive(Debug)]
enum Accepted {
    Dashboard(Permission),
    ApiKey,
}

enum Credential<'a> {
    Jwt {
        token: &'a str,
        permission: Permission,
    },
    ApiKey(&'a str),
}

pub trait AuthType {
    type State;

    fn begin(self, auth: Auth<Ready>) -> Auth<Self::State>;
}

impl AuthType for Dashboard {
    type State = NeedsPermission;

    fn begin(self, auth: Auth<Ready>) -> Auth<Self::State> {
        Auth {
            accepts: auth.accepts,
            resources: auth.resources,
            state: PhantomData,
        }
    }
}

impl AuthType for ApiKey {
    type State = Ready;

    fn begin(self, mut auth: Auth<Ready>) -> Auth<Self::State> {
        auth.accepts.push(Accepted::ApiKey);
        auth
    }
}

#[derive(Debug)]
pub struct Auth<State = Ready> {
    accepts: Vec<Accepted>,
    resources: Vec<ResourceId>,
    state: PhantomData<State>,
}

impl Auth<NeedsPermission> {
    pub fn check(self, permission: Permission) -> Auth<Ready> {
        let mut accepts = self.accepts;
        accepts.push(Accepted::Dashboard(permission));
        Auth {
            accepts,
            resources: self.resources,
            state: PhantomData,
        }
    }
}

impl Auth<Ready> {
    pub fn new<A: AuthType>(auth_type: A) -> Auth<A::State> {
        auth_type.begin(Self {
            accepts: Vec::new(),
            resources: Vec::new(),
            state: PhantomData,
        })
    }

    pub fn add_auth<A: AuthType>(self, auth_type: A) -> Auth<A::State> {
        auth_type.begin(self)
    }

    pub fn check(mut self, resource: ResourceId) -> Self {
        self.resources.push(resource);
        self
    }

    fn credential<'a>(&self, authorization: &'a str) -> Result<Credential<'a>, ReconAppError> {
        if let Some(token) = authorization.strip_prefix(BEARER_PREFIX) {
            self.accepts
                .iter()
                .find_map(|accepted| match accepted {
                    Accepted::Dashboard(permission) => Some(Credential::Jwt {
                        token,
                        permission: *permission,
                    }),
                    Accepted::ApiKey => None,
                })
                .ok_or_else(|| {
                    Report::new(ReconAppError::Unauthorized)
                        .attach("Dashboard auth is not accepted on this route")
                })
        } else if let Some(api_key) = authorization
            .strip_prefix(API_KEY_PREFIX)
            .filter(|key| !key.trim().is_empty())
        {
            self.accepts
                .iter()
                .find_map(|accepted| match accepted {
                    Accepted::ApiKey => Some(Credential::ApiKey(api_key)),
                    Accepted::Dashboard(_) => None,
                })
                .ok_or_else(|| {
                    Report::new(ReconAppError::Unauthorized)
                        .attach("API key auth is not accepted on this route")
                })
        } else {
            Err(Report::new(ReconAppError::Unauthorized).attach("Unable to parse the credential"))
        }
    }

    fn decode_jwt(token: &str, state: &AppState) -> Result<AuthContext, ReconAppError> {
        let decoding_key =
            DecodingKey::from_secret(state.config.auth.get_inner().jwt_secret.peek().as_ref());
        let claims = decode::<Claims>(token, &decoding_key, &Validation::default())
            .map(|data| data.claims)
            .change_context(ReconAppError::InvalidToken)?;

        if claims.user_id.is_empty() {
            return Err(
                Report::new(ReconAppError::Unauthorized).attach("Missing user_id in JWT claims")
            );
        }

        Ok(AuthContext {
            merchant_id: claims.merchant_id,
            profile_id: claims.profile_id,
            principal: Principal::User {
                user_id: claims.user_id,
            },
        })
    }

    async fn authenticate_api_key(
        request_api_key: &str,
        req: &HttpRequest,
        state: &AppState,
    ) -> Result<AuthContext, ReconAppError> {
        let hashed_api_key =
            PlaintextApiKey::from_request(request_api_key).hash(&state.api_key_hash_key);

        let api_key = state
            .store
            .find_active_api_key_by_hash(hashed_api_key.peek())
            .await
            .to_not_found_response(|| ReconAppError::Unauthorized)?;
        let key_id = &api_key.id;

        // No `expires_at` means the key never expires.
        if api_key
            .expires_at
            .is_some_and(|expires_at| expires_at <= date_time::now())
        {
            return Err(Report::new(ReconAppError::Unauthorized)
                .attach(format!("API key {key_id} has expired")));
        }

        let profile_id = get_header_value_by_key(auth_headers::X_PROFILE_ID.into(), req.headers())
            .change_context(ReconAppError::Unauthorized)?
            .get_required_value(auth_headers::X_PROFILE_ID)?
            .to_string();

        validate_merchant_and_profile(state, &api_key.merchant_id, &profile_id)
            .await
            .attach_with(|| format!("API key {key_id} used with an invalid profile"))?;

        Ok(AuthContext {
            merchant_id: api_key.merchant_id,
            profile_id,
            principal: Principal::ApiKey,
        })
    }

    fn check_resources(&self, auth: &AuthContext) -> Result<(), ReconAppError> {
        let in_scope = self.resources.iter().all(|resource| match resource {
            ResourceId::Merchant(merchant_id) => *merchant_id == auth.merchant_id,
            ResourceId::Profile(profile_id) => *profile_id == auth.profile_id,
        });

        if in_scope {
            Ok(())
        } else {
            Err(Report::new(ReconAppError::Unauthorized)
                .attach("Credential is not scoped to the resource in the path"))
        }
    }
}

impl AuthValidator for Auth<Ready> {
    type AuthData = AuthContext;

    async fn validate(
        &self,
        req: &HttpRequest,
        state: AppState,
    ) -> Result<Self::AuthData, ReconAppError> {
        match self.credential(get_authorization_header(req.headers())?)? {
            Credential::Jwt { token, permission } => {
                let auth = Self::decode_jwt(token, &state)?;
                self.check_resources(&auth)?;
                validate_merchant_and_profile(&state, &auth.merchant_id, &auth.profile_id).await?;

                state
                    .user_client
                    .authorize_user_token(
                        auth.merchant_id.clone(),
                        auth.profile_id.clone(),
                        AuthorizeUserTokenRequest {
                            token: Secret::new(token.to_string()),
                            permission,
                        },
                    )
                    .await
                    .switch()?;

                Ok(auth)
            }
            Credential::ApiKey(api_key) => {
                let auth = Self::authenticate_api_key(api_key, req, &state).await?;
                self.check_resources(&auth)?;
                Ok(auth)
            }
        }
    }
}

async fn validate_merchant_and_profile(
    state: &AppState,
    merchant_id: &MerchantId,
    profile_id: &str,
) -> Result<(), ReconAppError> {
    state
        .store
        .find_merchant_account_by_id(merchant_id)
        .await
        .to_not_found_response(|| ReconAppError::Unauthorized)?;

    let business_profile = state
        .store
        .find_business_profile_by_id(profile_id)
        .await
        .to_not_found_response(|| ReconAppError::Unauthorized)?;

    if business_profile.merchant_id != *merchant_id {
        return Err(Report::new(ReconAppError::Unauthorized));
    }

    Ok(())
}

pub fn get_authorization_header(headers: &HeaderMap) -> Result<&str, ReconAppError> {
    get_header_value_by_key(header::AUTHORIZATION.as_str().into(), headers)
        .change_context(ReconAppError::Unauthorized)?
        .get_required_value("authorization")
        .map(str::trim)
}

pub fn get_internal_api_key(headers: &HeaderMap) -> Result<&str, ReconAppError> {
    get_header_value_by_key(auth_headers::X_INTERNAL_API_KEY.into(), headers)?
        .get_required_value("x-internal-api-key")
}

pub fn get_header_value_by_key(
    key: String,
    headers: &HeaderMap,
) -> Result<Option<&str>, ReconAppError> {
    headers
        .get(&key)
        .map(|source_str| {
            source_str
                .to_str()
                .change_context(ReconAppError::InternalServerError)
                .attach(format!(
                    "Failed to convert header value to string for header key: {key}"
                ))
        })
        .transpose()
}
