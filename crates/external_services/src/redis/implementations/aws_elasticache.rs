//! Amazon ElastiCache (Redis or Valkey engine)

use error_stack::Report;

use super::connection::{self, ConnectionSettings};
use crate::redis::{
    config::AwsElastiCacheConfig,
    interfaces::{RedisConnection, RedisConnectionError, RedisInterface},
};

type Result<T, E> = core::result::Result<T, Report<E>>;

/// Amazon ElastiCache client
#[derive(Clone)]
pub struct AwsElastiCacheClient {
    connection: RedisConnection,
}

impl AwsElastiCacheClient {
    pub async fn new(config: &AwsElastiCacheConfig) -> Result<Self, RedisConnectionError> {
        let connection = connection::connect(ConnectionSettings {
            host: &config.host,
            port: config.port,
            // An auth token authenticates the `default` user.
            username: None,
            password: config.auth_token.as_ref(),
            tls_enabled: config.tls_enabled,
            tls_ca_certificate_path: None,
        })
        .await?;

        Ok(Self { connection })
    }
}

impl RedisInterface for AwsElastiCacheClient {
    fn connection(&self) -> Result<RedisConnection, RedisConnectionError> {
        Ok(self.connection.clone())
    }
}
