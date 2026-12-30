use async_trait::async_trait;
use common_utils::{api_key::ApiKeyHashKey, id_type::MerchantId};
use masking::Secret;
use services::UserClient;
use storage_impl::{
    api_key::ApiKeyReadInterface, business_profile::BusinessProfileReadInterface,
    merchant_account::MerchantAccountReadInterface,
};

pub use services::auth::{
    auth_headers, extract_token_from_header, get_authorization_header, get_header_value_by_key,
    get_internal_api_key, AdminApiAuth, ApiKeyAuth, AuthApiKey, AuthBusinessProfile, AuthError,
    AuthResult, AuthState, AuthValidator, Claims, InternalApiKeyAuth, JwtAuth, JwtOrApiKey, NoAuth,
};

use crate::{errors::conversions::StorageErrorExt, routes::AppState};

#[async_trait]
impl AuthState for AppState {
    fn admin_api_key(&self) -> &Secret<String> {
        &self.config.auth.get_inner().admin_api_key
    }

    fn internal_api_key(&self) -> &Secret<String> {
        &self.config.auth.get_inner().internal_api_key
    }

    fn jwt_secret(&self) -> &Secret<String> {
        &self.config.auth.get_inner().jwt_secret
    }

    fn api_key_hash_key(&self) -> &ApiKeyHashKey {
        &self.api_key_hash_key
    }

    fn user_client(&self) -> &UserClient {
        &self.user_client
    }

    async fn find_merchant_account_by_id(&self, merchant_id: &MerchantId) -> AuthResult<()> {
        self.store
            .find_merchant_account_by_id(merchant_id)
            .await
            .to_not_found_response(|| AuthError::Unauthorized)?;

        Ok(())
    }

    async fn find_business_profile_by_id(
        &self,
        profile_id: &str,
    ) -> AuthResult<AuthBusinessProfile> {
        let business_profile = self
            .store
            .find_business_profile_by_id(profile_id)
            .await
            .to_not_found_response(|| AuthError::Unauthorized)?;

        Ok(AuthBusinessProfile {
            merchant_id: business_profile.merchant_id,
        })
    }

    async fn find_active_api_key_by_hash(&self, hashed_api_key: &str) -> AuthResult<AuthApiKey> {
        let api_key = self
            .store
            .find_active_api_key_by_hash(hashed_api_key)
            .await
            .to_not_found_response(|| AuthError::Unauthorized)?;

        Ok(AuthApiKey {
            id: api_key.id,
            merchant_id: api_key.merchant_id,
            expires_at: api_key.expires_at,
        })
    }
}
