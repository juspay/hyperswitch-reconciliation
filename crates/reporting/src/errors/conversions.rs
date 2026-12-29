use diesel_models::errors::DatabaseError;
use error_stack::Report;

use super::ReportingAppError;

pub trait StorageErrorExt<T, E> {
    fn to_not_found_response(self, context: impl FnOnce() -> E) -> Result<T, Report<E>>;
}

impl<T> StorageErrorExt<T, ReportingAppError> for Result<T, Report<DatabaseError>> {
    fn to_not_found_response(
        self,
        context: impl FnOnce() -> ReportingAppError,
    ) -> Result<T, Report<ReportingAppError>> {
        self.map_err(|error| match error.current_context() {
            DatabaseError::NotFound => error.change_context(context()),
            _ => error.change_context(ReportingAppError::InternalServerError),
        })
    }
}
