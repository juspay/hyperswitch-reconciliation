use error_stack::Report;

use crate::redis::interfaces::{
    RedisClientResult, RedisConnection, RedisConnectionError, RedisInterface,
};

#[derive(Debug, Clone, Default)]
pub struct NoopRedisClient;

#[async_trait::async_trait]
impl RedisInterface for NoopRedisClient {
    async fn health_check(&self) -> RedisClientResult<(), RedisConnectionError> {
        Ok(())
    }

    fn connection(&self) -> RedisClientResult<RedisConnection, RedisConnectionError> {
        Err(Report::new(RedisConnectionError::NotConfigured))
    }
}
