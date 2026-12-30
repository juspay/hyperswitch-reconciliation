use actix_web::{
    http::header::{self, HeaderMap},
    HttpRequest,
};
use error_stack::ResultExt;

use super::{
    option_ext::OptionExt,
    types::{AuthError, AuthResult},
};

pub mod auth_headers {
    pub const X_INTERNAL_API_KEY: &str = "x-internal-api-key";
    pub const X_PROFILE_ID: &str = "x-profile-id";
}

pub fn extract_token_from_header(req: &HttpRequest) -> Option<String> {
    req.headers()
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(|token| token.to_string())
}

pub fn get_authorization_header(headers: &HeaderMap) -> AuthResult<&str> {
    get_header_value_by_key(header::AUTHORIZATION.as_str().into(), headers)
        .change_context(AuthError::Unauthorized)?
        .get_required_value("authorization")
        .map(str::trim)
}

pub fn get_internal_api_key(headers: &HeaderMap) -> AuthResult<&str> {
    get_header_value_by_key(auth_headers::X_INTERNAL_API_KEY.into(), headers)?
        .get_required_value("x-internal-api-key")
}

pub fn get_header_value_by_key(key: String, headers: &HeaderMap) -> AuthResult<Option<&str>> {
    headers
        .get(&key)
        .map(|source_str| {
            source_str
                .to_str()
                .change_context(AuthError::InternalServerError)
                .attach(format!(
                    "Failed to convert header value to string for header key: {key}"
                ))
        })
        .transpose()
}
