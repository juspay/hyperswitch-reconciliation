use ::redis::IntoConnectionInfo;
use error_stack::ResultExt;
use masking::{PeekInterface, Secret};

use crate::redis::interfaces::{RedisClientResult, RedisConnection, RedisConnectionError};

pub(super) struct ConnectionSettings<'a> {
    pub host: &'a str,
    pub port: u16,
    pub username: Option<&'a str>,
    pub password: Option<&'a Secret<String>>,
    pub tls_enabled: bool,
    pub tls_ca_certificate_path: Option<&'a str>,
}

pub(super) async fn connect(
    settings: ConnectionSettings<'_>,
) -> RedisClientResult<RedisConnection, RedisConnectionError> {
    if settings.tls_enabled {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    }

    client(&settings)?
        .get_connection_manager()
        .await
        .change_context(RedisConnectionError::ConnectionFailed)
}

fn connection_info(
    settings: &ConnectionSettings<'_>,
) -> RedisClientResult<::redis::ConnectionInfo, RedisConnectionError> {
    let scheme = if settings.tls_enabled {
        "rediss"
    } else {
        "redis"
    };
    let connection_info = format!("{scheme}://{}:{}", settings.host, settings.port)
        .into_connection_info()
        .change_context(RedisConnectionError::ConfigurationError)?;

    let mut redis_settings = connection_info.redis_settings().clone();
    if let Some(username) = settings.username {
        redis_settings = redis_settings.set_username(username);
    }
    if let Some(password) = settings.password {
        redis_settings = redis_settings.set_password(password.peek().clone());
    }

    Ok(connection_info.set_redis_settings(redis_settings))
}

fn client(
    settings: &ConnectionSettings<'_>,
) -> RedisClientResult<::redis::Client, RedisConnectionError> {
    let connection_info = connection_info(settings)?;

    match settings.tls_ca_certificate_path {
        Some(path) => {
            let root_cert = std::fs::read(path)
                .change_context(RedisConnectionError::ConfigurationError)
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
    .change_context(RedisConnectionError::ConfigurationError)
}
