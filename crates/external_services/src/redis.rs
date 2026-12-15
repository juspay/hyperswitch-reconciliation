//! Redis (Amazon ElastiCache, OCI Cache, self-hosted, Noop)

pub mod config;
pub mod handlers;
pub mod implementations;
pub mod interfaces;

pub use config::{AwsElastiCacheConfig, OciCacheConfig, RedisConfig, SelfHostedRedisConfig};
pub use handlers::RedisHandler;
pub use interfaces::{RedisConnection, RedisConnectionError, RedisInterface};
