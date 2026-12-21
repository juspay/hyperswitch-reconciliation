pub use ::redis::aio::ConnectionManager as RedisConnection;
use error_stack::Report;

pub type RedisClientResult<T, E> = Result<T, Report<E>>;

pub trait RedisInterface: Send + Sync {
    /// A handle to run commands on. It is cheap to clone, multiplexes commands over one
    /// connection, and reconnects by itself. The noop backend has none and returns
    /// [`RedisConnectionError::NotConfigured`].
    fn connection(&self) -> RedisClientResult<RedisConnection, RedisConnectionError>;
}

/// Errors while configuring, establishing or obtaining a Redis connection.
/// Command errors are returned by the `redis` crate, not this type.
#[derive(Debug, thiserror::Error)]
pub enum RedisConnectionError {
    #[error("Invalid Redis configuration")]
    ConfigurationError,

    #[error("Failed to connect to Redis")]
    ConnectionFailed,

    /// The noop backend is selected
    #[error("Redis is not configured")]
    NotConfigured,
}
