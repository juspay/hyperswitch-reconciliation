use actix_web::HttpRequest;
use async_trait::async_trait;
use common_utils::{api_key::ApiKeyHashKey, id_type::MerchantId};
use masking::Secret;

use super::types::{AuthApiKey, AuthBusinessProfile, AuthResult};
use external_services::UserClient;

/// Lookups return `Unauthorized` when no row is found, `InternalServerError` otherwise.
#[async_trait]
pub trait AuthState: Send + Sync {
    fn admin_api_key(&self) -> &Secret<String>;
    fn internal_api_key(&self) -> &Secret<String>;
    fn jwt_secret(&self) -> &Secret<String>;
    fn api_key_hash_key(&self) -> &ApiKeyHashKey;
    fn user_client(&self) -> &UserClient;

    async fn find_merchant_account_by_id(&self, merchant_id: &MerchantId) -> AuthResult<()>;
    async fn find_business_profile_by_id(
        &self,
        profile_id: &str,
    ) -> AuthResult<AuthBusinessProfile>;
    async fn find_active_api_key_by_hash(&self, hashed_api_key: &str) -> AuthResult<AuthApiKey>;
}

/// Trait for different authentication validators
pub trait AuthValidator {
    type AuthData: Send;

    async fn validate<S: AuthState>(
        &self,
        req: &HttpRequest,
        state: &S,
    ) -> AuthResult<Self::AuthData>;
}
