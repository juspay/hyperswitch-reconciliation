//! Redis handler implementation

use std::sync::Arc;

use super::{
    config::RedisConfig,
    implementations::{
        AwsElastiCacheClient, NoopRedisClient, OciCacheClient, SelfHostedRedisClient,
    },
    interfaces::{RedisConnection, RedisConnectionError, RedisInterface},
};

type Result<T, E> = core::result::Result<T, error_stack::Report<E>>;

/// Handler for the configured Redis backend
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
    pub async fn from_config(config: &RedisConfig) -> Result<Self, RedisConnectionError> {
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

    /// A handle to run commands on the configured backend
    pub fn connection(&self) -> Result<RedisConnection, RedisConnectionError> {
        self.redis.connection()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// Needs a Redis on localhost:6379 (`docker compose up redis`), so it is not part of the
    /// default run: `cargo test -p external_services redis -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn connects_and_pings_with_default_port() {
        let config: RedisConfig = serde_json::from_str(
            r#"{"redis_backend": "self_hosted", "self_hosted": {"host": "localhost"}}"#,
        )
        .unwrap();
        assert!(matches!(
            &config,
            RedisConfig::SelfHosted { self_hosted } if self_hosted.port == 6379
        ));

        let mut connection = RedisHandler::from_config(&config)
            .await
            .unwrap()
            .connection()
            .unwrap();
        let pong: String = ::redis::cmd("PING")
            .query_async(&mut connection)
            .await
            .unwrap();
        assert_eq!(pong, "PONG");
    }

    #[tokio::test]
    async fn defaults_to_noop_without_a_connection() {
        let handler = RedisHandler::from_config(&RedisConfig::default())
            .await
            .unwrap();
        let error = handler.connection().err().unwrap();
        assert_eq!(
            error.current_context(),
            &RedisConnectionError::NotConfigured
        );
    }
}
