//! Redis implementations

pub mod aws_elasticache;
mod connection;
pub mod noop;
pub mod oci_cache;
pub mod self_hosted;

pub use aws_elasticache::AwsElastiCacheClient;
pub use noop::NoopRedisClient;
pub use oci_cache::OciCacheClient;
pub use self_hosted::SelfHostedRedisClient;
