use std::sync::Arc;

use error_stack::{Report, ResultExt};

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
    pub async fn from_config(
        config: &RedisConfig,
    ) -> RedisClientResult<Self, RedisConnectionError> {
        config.validate().map_err(|validation_error| {
            Report::new(RedisConnectionError::ConfigurationError).attach(validation_error)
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

    /// Check the configured connection without reading or writing cache keys.
    pub async fn health_check(&self) -> RedisClientResult<(), RedisConnectionError> {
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
