//! No-op Redis implementation - local and CI, where no Redis is running

use error_stack::Report;

use crate::redis::interfaces::{RedisConnection, RedisConnectionError, RedisInterface};

type Result<T, E> = core::result::Result<T, Report<E>>;

/// No-op Redis client
#[derive(Debug, Clone, Default)]
pub struct NoopRedisClient;

impl RedisInterface for NoopRedisClient {
    fn connection(&self) -> Result<RedisConnection, RedisConnectionError> {
        Err(Report::new(RedisConnectionError::NotConfigured))
    }
}
