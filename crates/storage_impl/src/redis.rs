//! Redis access owned by the storage layer. Backend setup lives in `external_services`.

use error_stack::Report;

use external_services::{RedisConnection, RedisConnectionError, RedisHandler};

use crate::Store;

/// Connection access for Redis-backed storage operations.
/// Domain-specific operations belong in storage interfaces, not application handlers.
pub trait RedisConnInterface {
    fn get_redis_conn(&self) -> Result<RedisConnection, Report<RedisConnectionError>>;
}

/// Storage-layer owner of the configured Redis client. Defaults to no Redis connection.
#[derive(Clone, Default)]
pub struct RedisStore {
    client: RedisHandler,
}

impl RedisStore {
    pub fn new(client: RedisHandler) -> Self {
        Self { client }
    }
}

impl RedisConnInterface for RedisStore {
    fn get_redis_conn(&self) -> Result<RedisConnection, Report<RedisConnectionError>> {
        self.client.connection()
    }
}

impl Store {
    pub async fn redis_health_check(&self) -> Result<(), Report<RedisConnectionError>> {
        self.redis_store().client.health_check().await
    }
}

impl RedisConnInterface for Store {
    fn get_redis_conn(&self) -> Result<RedisConnection, Report<RedisConnectionError>> {
        self.redis_store().get_redis_conn()
    }
}
