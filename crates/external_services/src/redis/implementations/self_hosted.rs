//! A Redis or Valkey server run by hand - local Docker

use error_stack::Report;

use super::connection::{self, ConnectionSettings};
use crate::redis::{
    config::SelfHostedRedisConfig,
    interfaces::{RedisConnection, RedisConnectionError, RedisInterface},
};

type Result<T, E> = core::result::Result<T, Report<E>>;

/// Self-hosted Redis client
#[derive(Clone)]
pub struct SelfHostedRedisClient {
    connection: RedisConnection,
}

impl SelfHostedRedisClient {
    pub async fn new(config: &SelfHostedRedisConfig) -> Result<Self, RedisConnectionError> {
        let connection = connection::connect(ConnectionSettings {
            host: &config.host,
            port: config.port,
            username: config.username.as_deref(),
            password: config.password.as_ref(),
            tls_enabled: config.tls_enabled,
            tls_ca_certificate_path: config.tls_ca_certificate_path.as_deref(),
        })
        .await?;

        Ok(Self { connection })
    }
}

impl RedisInterface for SelfHostedRedisClient {
    fn connection(&self) -> Result<RedisConnection, RedisConnectionError> {
        Ok(self.connection.clone())
    }
}
