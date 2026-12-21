//! No-op Redis implementation - local and CI, where no Redis is running

use error_stack::Report;

use crate::redis::interfaces::{
    RedisClientResult, RedisConnection, RedisConnectionError, RedisInterface,
};

#[derive(Debug, Clone, Default)]
pub struct NoopRedisClient;

impl RedisInterface for NoopRedisClient {
    fn connection(&self) -> RedisClientResult<RedisConnection, RedisConnectionError> {
        Err(Report::new(RedisConnectionError::NotConfigured))
    }
}
