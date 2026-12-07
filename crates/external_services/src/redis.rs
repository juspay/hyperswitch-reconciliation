//! Redis (Valkey) connection

use ::redis::IntoConnectionInfo;
use async_trait::async_trait;
use common_utils::errors::CustomResult;
use error_stack::{Report, ResultExt};
use masking::{PeekInterface, Secret};
use recon_interfaces::secrets_interface::{
    secret_handler::SecretsHandler,
    secret_state::{RawSecret, SecretStateContainer, SecuredSecret},
    SecretManagementInterface, SecretsManagementError,
};
use serde::Deserialize;

pub use ::redis::aio::ConnectionManager as RedisConnection;

#[derive(Debug, thiserror::Error)]
pub enum RedisError {
    #[error("Invalid Redis configuration")]
    InvalidConfiguration,
    #[error("Failed to connect to Redis")]
    ConnectionFailed,
}

/// Connection settings for recon's own Redis, a single-endpoint (non-cluster) server. Field names
/// match Hyperswitch's `[redis]` section.
#[derive(Debug, Clone, Deserialize)]
pub struct RedisConfig {
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    /// Username for Redis ACL authentication. When unset, the `default` user is assumed. Needs
    /// `password`.
    #[serde(default)]
    pub username: Option<String>,
    /// Password for Redis `AUTH`. When unset, the connection is unauthenticated.
    #[serde(default)]
    pub password: Option<Secret<String>>,
    /// Connect over TLS (`rediss://`). The server certificate is verified against the platform's
    /// trusted CA roots unless `tls_ca_certificate_path` is set.
    #[serde(default)]
    pub tls_enabled: bool,
    /// Path to a PEM file with the CA certificate(s) to verify the server certificate against,
    /// instead of the platform's trusted CA roots, for a server whose certificate is issued by a
    /// private CA. Only applicable when `tls_enabled` is `true`.
    #[serde(default)]
    pub tls_ca_certificate_path: Option<String>,
}

fn default_port() -> u16 {
    6379
}

impl RedisConfig {
    /// Connects eagerly so a wrong host fails startup instead of the first command. The returned
    /// handle is cheap to clone, multiplexes commands over one connection, and reconnects by itself.
    pub async fn connect(&self) -> CustomResult<RedisConnection, RedisError> {
        self.validate()?;

        if self.tls_enabled {
            // The `redis` crate takes the process-level rustls provider, and rustls cannot pick
            // one by itself here because both `aws-lc-rs` and `ring` are compiled in: without
            // this the first TLS connection panics. An `Err` only means one is already installed.
            let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        }

        self.client()?
            .get_connection_manager()
            .await
            .change_context(RedisError::ConnectionFailed)
    }

    fn validate(&self) -> CustomResult<(), RedisError> {
        if self.username.is_some() && self.password.is_none() {
            return Err(Report::new(RedisError::InvalidConfiguration)
                .attach("Redis `password` must be specified when `username` is set"));
        }
        if self.tls_ca_certificate_path.is_some() && !self.tls_enabled {
            return Err(Report::new(RedisError::InvalidConfiguration).attach(
                "Redis `tls_ca_certificate_path` is only applicable when `tls_enabled` is `true`",
            ));
        }
        Ok(())
    }

    /// Credentials are set on the settings, not in the URL, so they need no percent-encoding.
    fn connection_info(&self) -> CustomResult<::redis::ConnectionInfo, RedisError> {
        let scheme = if self.tls_enabled { "rediss" } else { "redis" };
        let connection_info = format!("{scheme}://{}:{}", self.host, self.port)
            .into_connection_info()
            .change_context(RedisError::InvalidConfiguration)?;

        let mut redis_settings = connection_info.redis_settings().clone();
        if let Some(username) = &self.username {
            redis_settings = redis_settings.set_username(username.clone());
        }
        if let Some(password) = &self.password {
            redis_settings = redis_settings.set_password(password.peek().clone());
        }

        Ok(connection_info.set_redis_settings(redis_settings))
    }

    /// With a CA certificate file configured, the server certificate is verified against it
    /// instead of the platform's trusted CA roots.
    fn client(&self) -> CustomResult<::redis::Client, RedisError> {
        let connection_info = self.connection_info()?;

        match &self.tls_ca_certificate_path {
            Some(path) => {
                let root_cert = std::fs::read(path)
                    .change_context(RedisError::InvalidConfiguration)
                    .attach_with(|| {
                        format!("Failed to read the Redis CA certificate file at `{path}`")
                    })?;
                ::redis::Client::build_with_tls(
                    connection_info,
                    ::redis::TlsCertificates {
                        client_tls: None,
                        root_cert: Some(root_cert),
                    },
                )
            }
            None => ::redis::Client::open(connection_info),
        }
        .change_context(RedisError::InvalidConfiguration)
    }
}

#[async_trait]
impl SecretsHandler for RedisConfig {
    async fn convert_to_raw_secret(
        value: SecretStateContainer<Self, SecuredSecret>,
        secret_management_client: &dyn SecretManagementInterface,
    ) -> CustomResult<SecretStateContainer<Self, RawSecret>, SecretsManagementError> {
        let password = match value.get_inner().password.clone() {
            Some(password) => Some(secret_management_client.get_secret(password).await?),
            None => None,
        };

        Ok(value.transition_state(|config| Self { password, ..config }))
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
        let config: RedisConfig = serde_json::from_str(r#"{"host": "localhost"}"#).unwrap();
        assert_eq!(config.port, 6379);

        let mut connection = config.connect().await.unwrap();
        let pong: String = ::redis::cmd("PING")
            .query_async(&mut connection)
            .await
            .unwrap();
        assert_eq!(pong, "PONG");
    }
}
