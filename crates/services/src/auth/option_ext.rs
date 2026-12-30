use error_stack::Report;

use super::types::{AuthError, AuthResult};

/// Extension trait for extracting required values from `Option<T>` with useful errors
pub trait OptionExt<T> {
    fn get_required_value(self, field_name: &'static str) -> AuthResult<T>;
}

impl<T> OptionExt<T> for Option<T> {
    fn get_required_value(self, field_name: &'static str) -> AuthResult<T> {
        self.ok_or_else(|| {
            Report::new(AuthError::Unauthorized)
                .attach(format!("Missing required field or header: {field_name}"))
        })
    }
}
