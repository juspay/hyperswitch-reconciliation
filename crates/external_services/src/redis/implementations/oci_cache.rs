use super::connection::{self, ConnectionSettings};
use crate::redis::{
    config::OciCacheConfig,
    interfaces::{RedisClientResult, RedisConnection, RedisConnectionError, RedisInterface},
};

#[derive(Clone)]
pub struct OciCacheClient {
    connection: RedisConnection,
}

impl OciCacheClient {
    pub async fn new(config: &OciCacheConfig) -> RedisClientResult<Self, RedisConnectionError> {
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
    fn connection(&self) -> RedisClientResult<RedisConnection, RedisConnectionError> {
        Ok(self.connection.clone())
    }
}
