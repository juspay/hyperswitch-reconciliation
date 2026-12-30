//! Request authentication
//!
//! Each validator checks one kind of credential. The application implements `AuthState` to give the
//! validators their secrets and database lookups.

pub mod headers;
pub mod implementations;
pub mod interfaces;
pub mod types;

pub use headers::{auth_headers, get_required_header_value};
pub use implementations::{
    admin_api_auth::AdminApiAuth, api_key_auth::ApiKeyAuth,
    internal_api_key_auth::InternalApiKeyAuth, jwt_auth::JwtAuth, jwt_or_api_key::JwtOrApiKey,
    no_auth::NoAuth,
};
pub use interfaces::{AuthState, AuthValidator};
pub use types::{AuthApiKey, AuthBusinessProfile, AuthError, AuthResult, Claims};
