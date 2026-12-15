//! Redis interfaces and error types

pub use ::redis::aio::ConnectionManager as RedisConnection;

type Result<T, E> = core::result::Result<T, error_stack::Report<E>>;

/// Redis connection access
pub trait RedisInterface: Send + Sync {
    /// A handle to run commands on. It is cheap to clone, multiplexes commands over one
    /// connection, and reconnects by itself. The noop backend has none and returns
    /// [`RedisConnectionError::NotConfigured`].
    fn connection(&self) -> Result<RedisConnection, RedisConnectionError>;
}

/// Errors while configuring, establishing or obtaining a Redis connection.
/// Command errors are returned by the `redis` crate, not this type.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum RedisConnectionError {
    /// Redis backend configuration error
    #[error("Invalid Redis configuration")]
    ConfigurationError,

    /// The server could not be reached or rejected the connection
    #[error("Failed to connect to Redis")]
    ConnectionFailed,

    /// The noop backend is selected
    #[error("Redis is not configured")]
    NotConfigured,
}
