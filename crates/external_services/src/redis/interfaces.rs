pub use ::redis::aio::ConnectionManager as RedisConnection;
use error_stack::{Report, ResultExt};

pub type RedisClientResult<T, E> = Result<T, Report<E>>;

#[async_trait::async_trait]
pub trait RedisInterface: Send + Sync {
    fn connection(&self) -> RedisClientResult<RedisConnection, RedisConnectionError>;

    /// Check the configured connection without reading or writing cache keys.
    async fn health_check(&self) -> RedisClientResult<(), RedisConnectionError> {
        let mut connection = self.connection()?;
        let response = ::redis::cmd("PING")
            .query_async::<String>(&mut connection)
            .await
            .change_context(RedisConnectionError::HealthCheckFailed)?;
        if response == "PONG" {
            Ok(())
        } else {
            Err(Report::new(RedisConnectionError::HealthCheckFailed))
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RedisConnectionError {
    #[error("Invalid Redis configuration")]
    ConfigurationError,

    #[error("Failed to connect to Redis")]
    ConnectionFailed,

    #[error("Redis did not respond to PING with PONG")]
    HealthCheckFailed,

    #[error("Redis is not configured")]
    NotConfigured,
}
