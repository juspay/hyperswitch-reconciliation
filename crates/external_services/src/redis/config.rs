//! Redis configuration

use async_trait::async_trait;
use error_stack::Report;
use futures::future::OptionFuture;
use masking::Secret;
use recon_interfaces::secrets_interface::{
    secret_handler::SecretsHandler,
    secret_state::{RawSecret, SecretStateContainer, SecuredSecret},
    SecretManagementInterface, SecretsManagementError,
};
use serde::Deserialize;

type RedisConfigResult<T, E> = Result<T, Report<E>>;

/// Configuration for Redis backends
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(tag = "redis_backend")]
#[serde(rename_all = "snake_case")]
pub enum RedisConfig {
    /// No Redis - local and CI default
    #[default]
    Noop,
    /// Amazon ElastiCache
    AwsElasticache {
        aws_elasticache: AwsElastiCacheConfig,
    },
    /// OCI Cache
    OciCache { oci_cache: OciCacheConfig },
    /// A Redis or Valkey server run by hand, such as the local Docker container
    SelfHosted { self_hosted: SelfHostedRedisConfig },
}

impl RedisConfig {
    /// Validates the Redis configuration
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::AwsElasticache { aws_elasticache } => aws_elasticache.validate(),
            Self::OciCache { oci_cache } => oci_cache.validate(),
            Self::SelfHosted { self_hosted } => self_hosted.validate(),
            Self::Noop => Ok(()),
        }
    }
}

fn default_port() -> u16 {
    6379
}

/// Amazon ElastiCache configuration (single endpoint, cluster mode disabled)
#[derive(Debug, Clone, Deserialize)]
pub struct AwsElastiCacheConfig {
    /// Primary endpoint of the replication group
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    /// Set when the replication group has in-transit encryption on. ElastiCache certificates
    /// are publicly trusted, so no CA file is needed.
    #[serde(default)]
    pub tls_enabled: bool,
    /// The replication group's auth token. ElastiCache only accepts one with in-transit
    /// encryption on.
    #[serde(default)]
    pub auth_token: Option<Secret<String>>,
}

impl AwsElastiCacheConfig {
    /// Validates the Amazon ElastiCache configuration
    pub fn validate(&self) -> Result<(), String> {
        if self.host.trim().is_empty() {
            return Err("Amazon ElastiCache host cannot be empty".to_string());
        }
        if self.auth_token.is_some() && !self.tls_enabled {
            return Err(
                "Amazon ElastiCache `auth_token` requires `tls_enabled` to be `true`".to_string(),
            );
        }
        Ok(())
    }
}

/// OCI Cache configuration (non-sharded). The service only accepts TLS, so there is no
/// `tls_enabled` switch.
#[derive(Debug, Clone, Deserialize)]
pub struct OciCacheConfig {
    /// Primary endpoint of the cluster
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    /// Path to a PEM file with the CA certificate(s) to verify the server certificate against.
    /// When unset, the platform's trusted CA roots are used.
    #[serde(default)]
    pub tls_ca_certificate_path: Option<String>,
}

impl OciCacheConfig {
    /// Validates the OCI Cache configuration
    pub fn validate(&self) -> Result<(), String> {
        if self.host.trim().is_empty() {
            return Err("OCI Cache host cannot be empty".to_string());
        }
        Ok(())
    }
}

/// Configuration for a self-hosted Redis or Valkey server. Field names match Hyperswitch's
/// `[redis]` section.
#[derive(Debug, Clone, Deserialize)]
pub struct SelfHostedRedisConfig {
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
    /// instead of the platform's trusted CA roots. Only applicable when `tls_enabled` is `true`.
    #[serde(default)]
    pub tls_ca_certificate_path: Option<String>,
}

impl SelfHostedRedisConfig {
    /// Validates the self-hosted Redis configuration
    pub fn validate(&self) -> Result<(), String> {
        if self.host.trim().is_empty() {
            return Err("Redis host cannot be empty".to_string());
        }
        if self.username.is_some() && self.password.is_none() {
            return Err("Redis `password` must be specified when `username` is set".to_string());
        }
        if self.tls_ca_certificate_path.is_some() && !self.tls_enabled {
            return Err(
                "Redis `tls_ca_certificate_path` is only applicable when `tls_enabled` is `true`"
                    .to_string(),
            );
        }
        Ok(())
    }
}

#[async_trait]
impl SecretsHandler for RedisConfig {
    async fn convert_to_raw_secret(
        value: SecretStateContainer<Self, SecuredSecret>,
        secret_management_client: &dyn SecretManagementInterface,
    ) -> RedisConfigResult<SecretStateContainer<Self, RawSecret>, SecretsManagementError> {
        let config = match value.get_inner().clone() {
            Self::AwsElasticache { aws_elasticache } => {
                let auth_token = OptionFuture::from(
                    aws_elasticache
                        .auth_token
                        .map(|auth_token| secret_management_client.get_secret(auth_token)),
                )
                .await
                .transpose()?;
                Self::AwsElasticache {
                    aws_elasticache: AwsElastiCacheConfig {
                        auth_token,
                        ..aws_elasticache
                    },
                }
            }
            Self::SelfHosted { self_hosted } => {
                let password = OptionFuture::from(
                    self_hosted
                        .password
                        .map(|password| secret_management_client.get_secret(password)),
                )
                .await
                .transpose()?;
                Self::SelfHosted {
                    self_hosted: SelfHostedRedisConfig {
                        password,
                        ..self_hosted
                    },
                }
            }
            Self::OciCache { oci_cache } => Self::OciCache { oci_cache },
            Self::Noop => Self::Noop,
        };

        Ok(value.transition_state(|_| config))
    }
}
