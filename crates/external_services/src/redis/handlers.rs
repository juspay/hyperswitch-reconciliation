use std::sync::Arc;

use super::{
    config::RedisConfig,
    implementations::{
        AwsElastiCacheClient, NoopRedisClient, OciCacheClient, SelfHostedRedisClient,
    },
    interfaces::{RedisClientResult, RedisConnection, RedisConnectionError, RedisInterface},
};

#[derive(Clone)]
pub struct RedisHandler {
    redis: Arc<dyn RedisInterface>,
}

impl Default for RedisHandler {
    fn default() -> Self {
        Self {
            redis: Arc::new(NoopRedisClient),
        }
    }
}

impl RedisHandler {
    /// Creates a Redis handler from configuration. Connects eagerly, so a wrong host fails
    /// startup instead of the first command.
    pub async fn from_config(
        config: &RedisConfig,
    ) -> RedisClientResult<Self, RedisConnectionError> {
        config.validate().map_err(|validation_error| {
            error_stack::Report::new(RedisConnectionError::ConfigurationError)
                .attach(validation_error)
        })?;

        let redis: Arc<dyn RedisInterface> = match config {
            RedisConfig::AwsElasticache { aws_elasticache } => {
                Arc::new(AwsElastiCacheClient::new(aws_elasticache).await?)
            }
            RedisConfig::OciCache { oci_cache } => Arc::new(OciCacheClient::new(oci_cache).await?),
            RedisConfig::SelfHosted { self_hosted } => {
                Arc::new(SelfHostedRedisClient::new(self_hosted).await?)
            }
            RedisConfig::Noop => Arc::new(NoopRedisClient),
        };

        Ok(Self { redis })
    }

    pub fn connection(&self) -> RedisClientResult<RedisConnection, RedisConnectionError> {
        self.redis.connection()
    }
}
