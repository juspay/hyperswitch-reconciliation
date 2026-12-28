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
enum RedisBackend {
    Noop,
    Connected(Arc<dyn RedisInterface>),
}

#[derive(Clone)]
pub struct RedisHandler {
    redis: RedisBackend,
}

impl Default for RedisHandler {
    fn default() -> Self {
        Self {
            redis: RedisBackend::Noop,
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

        let redis = match config {
            RedisConfig::AwsElasticache { aws_elasticache } => {
                RedisBackend::Connected(Arc::new(AwsElastiCacheClient::new(aws_elasticache).await?))
            }
            RedisConfig::OciCache { oci_cache } => {
                RedisBackend::Connected(Arc::new(OciCacheClient::new(oci_cache).await?))
            }
            RedisConfig::SelfHosted { self_hosted } => {
                RedisBackend::Connected(Arc::new(SelfHostedRedisClient::new(self_hosted).await?))
            }
            RedisConfig::Noop => RedisBackend::Noop,
        };

        Ok(Self { redis })
    }

    pub fn connection(&self) -> RedisClientResult<RedisConnection, RedisConnectionError> {
        match &self.redis {
            RedisBackend::Noop => NoopRedisClient.connection(),
            RedisBackend::Connected(client) => client.connection(),
        }
    }

    /// Check the configured connection without reading or writing cache keys.
    pub async fn health_check(&self) -> RedisClientResult<(), RedisConnectionError> {
        let mut connection = match &self.redis {
            RedisBackend::Noop => return Ok(()),
            RedisBackend::Connected(client) => client.connection()?,
        };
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
