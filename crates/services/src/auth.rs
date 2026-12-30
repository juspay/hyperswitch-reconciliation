//! Request authentication
//!
//! Each validator checks one kind of credential. The application implements `AuthState` to give the
//! validators their secrets and database lookups.

pub mod headers;
pub mod implementations;
pub mod interfaces;
mod option_ext;
pub mod types;

pub use headers::{
    auth_headers, extract_token_from_header, get_authorization_header, get_header_value_by_key,
    get_internal_api_key,
};
pub use implementations::{
    admin_api_auth::AdminApiAuth, api_key_auth::ApiKeyAuth,
    internal_api_key_auth::InternalApiKeyAuth, jwt_auth::JwtAuth, jwt_or_api_key::JwtOrApiKey,
    no_auth::NoAuth,
};
pub use interfaces::{AuthState, AuthValidator};
pub use types::{AuthApiKey, AuthBusinessProfile, AuthError, AuthResult, Claims};
