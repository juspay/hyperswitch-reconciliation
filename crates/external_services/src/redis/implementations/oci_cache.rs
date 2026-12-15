//! OCI Cache

use error_stack::Report;

use super::connection::{self, ConnectionSettings};
use crate::redis::{
    config::OciCacheConfig,
    interfaces::{RedisConnection, RedisConnectionError, RedisInterface},
};

type Result<T, E> = core::result::Result<T, Report<E>>;

/// OCI Cache client
#[derive(Clone)]
pub struct OciCacheClient {
    connection: RedisConnection,
}

impl OciCacheClient {
    pub async fn new(config: &OciCacheConfig) -> Result<Self, RedisConnectionError> {
        let connection = connection::connect(ConnectionSettings {
            host: &config.host,
            port: config.port,
            username: None,
            password: None,
            // OCI Cache only accepts TLS.
            tls_enabled: true,
            tls_ca_certificate_path: config.tls_ca_certificate_path.as_deref(),
        })
        .await?;

        Ok(Self { connection })
    }
}

impl RedisInterface for OciCacheClient {
    fn connection(&self) -> Result<RedisConnection, RedisConnectionError> {
        Ok(self.connection.clone())
    }
}
