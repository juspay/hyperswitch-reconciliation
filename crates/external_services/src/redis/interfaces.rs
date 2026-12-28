pub use ::redis::aio::ConnectionManager as RedisConnection;
use error_stack::Report;

pub type RedisClientResult<T, E> = Result<T, Report<E>>;

pub trait RedisInterface: Send + Sync {
    fn connection(&self) -> RedisClientResult<RedisConnection, RedisConnectionError>;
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
