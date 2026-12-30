use actix_web::http::header::HeaderMap;
use error_stack::{Report, ResultExt};

use super::types::{AuthError, AuthResult};

pub mod auth_headers {
    pub const AUTHORIZATION: &str = "authorization";
    pub const X_INTERNAL_API_KEY: &str = "x-internal-api-key";
    pub const X_PROFILE_ID: &str = "x-profile-id";
}

pub mod auth_prefixes {
    pub const BEARER_PREFIX: &str = "Bearer ";
    pub const API_KEY_PREFIX: &str = "api-key=";
    pub const ADMIN_API_KEY_PREFIX: &str = "admin-api-key=";
}

pub fn get_required_header_value<'a>(
    name: &'static str,
    headers: &'a HeaderMap,
) -> AuthResult<&'a str> {
    headers
        .get(name)
        .ok_or_else(|| {
            Report::new(AuthError::Unauthorized).attach(format!("Missing required header: {name}"))
        })?
        .to_str()
        .change_context(AuthError::Unauthorized)
        .attach_with(|| format!("Failed to convert header value to string for header key: {name}"))
}
