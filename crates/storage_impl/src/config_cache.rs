//! Redis cache for the configuration that recon reads again for every staging entry.
//!
//! Every write to a profile's configuration raises the profile's generation. A cached value
//! carries the generation read before it was loaded and is ignored once the two differ, so a
//! load that overlaps a write cannot leave the old value behind.

use std::{future::Future, time::Duration};

use diesel_models::StorageResult;
use recon_env::logging;
use redis::{AsyncCommands, RedisResult};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::{redis::RedisConnInterface, Store};

const TIME_TO_LIVE_SECONDS: u64 = 60;
const COMMAND_TIMEOUT: Duration = Duration::from_millis(100);

#[derive(Serialize, Deserialize)]
struct CachedConfig<T> {
    generation: i64,
    value: T,
}

fn generation_key(profile_id: &str) -> String {
    format!("recon:config:{profile_id}:generation")
}

fn value_key(profile_id: &str, name: &str) -> String {
    format!("recon:config:{profile_id}:{name}")
}

fn current_value<T: DeserializeOwned>(cached: Option<String>, generation: i64) -> Option<T> {
    cached
        .and_then(|json| serde_json::from_str::<CachedConfig<T>>(&json).ok())
        .filter(|cached| cached.generation == generation)
        .map(|cached| cached.value)
}

async fn run_command<T>(
    name: &str,
    command: impl Future<Output = RedisResult<T>> + Send,
) -> Option<T> {
    let start = std::time::Instant::now();
    let result = tokio::time::timeout(COMMAND_TIMEOUT, command).await;
    let time_elapsed = start.elapsed();

    match result {
        Ok(Ok(value)) => {
            logging::debug!("Redis operation: {name}, Duration: {time_elapsed:?}");
            Some(value)
        }
        Ok(Err(error)) => {
            logging::warn!("Redis operation {name} failed: {error}");
            None
        }
        Err(_) => {
            logging::warn!("Redis operation {name} timed out after {time_elapsed:?}");
            None
        }
    }
}

impl Store {
    /// Returns the profile's cached configuration `name`, or loads and caches it. `name` must
    /// identify the loaded value completely. Without a working Redis it only loads.
    pub(crate) async fn get_or_load_config<T>(
        &self,
        profile_id: &str,
        name: &str,
        load: impl Future<Output = StorageResult<T>> + Send,
    ) -> StorageResult<T>
    where
        T: Serialize + DeserializeOwned + Send + Sync,
    {
        let Ok(mut redis) = self.get_redis_conn() else {
            return load.await;
        };

        let value_key = value_key(profile_id, name);
        let keys = [generation_key(profile_id), value_key.clone()];
        let Some((generation, cached)) = run_command(
            "GetConfig",
            redis.mget::<_, (Option<i64>, Option<String>)>(&keys),
        )
        .await
        else {
            return load.await;
        };

        let generation = generation.unwrap_or_default();
        if let Some(value) = current_value(cached, generation) {
            return Ok(value);
        }

        let cached = CachedConfig {
            generation,
            value: load.await?,
        };
        match serde_json::to_string(&cached) {
            Ok(json) => {
                run_command(
                    "SetConfig",
                    redis.set_ex::<_, _, ()>(value_key, json, TIME_TO_LIVE_SECONDS),
                )
                .await;
            }
            Err(error) => logging::warn!("Failed to serialize a configuration to cache: {error}"),
        }

        Ok(cached.value)
    }

    /// Must be called after the write is committed. If it fails, readers see the old
    /// configuration until the cached value expires.
    pub(crate) async fn invalidate_configs(&self, profile_id: &str) {
        if let Ok(mut redis) = self.get_redis_conn() {
            run_command(
                "InvalidateConfigs",
                redis.incr::<_, _, i64>(generation_key(profile_id), 1),
            )
            .await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cached(generation: i64) -> Option<String> {
        serde_json::to_string(&CachedConfig {
            generation,
            value: "config".to_string(),
        })
        .ok()
    }

    #[test]
    fn a_value_of_the_current_generation_is_used() {
        assert_eq!(
            current_value::<String>(cached(3), 3),
            Some("config".to_string())
        );
    }

    #[test]
    fn a_value_of_another_generation_is_ignored() {
        assert_eq!(current_value::<String>(cached(3), 4), None);
    }

    #[test]
    fn a_missing_or_unreadable_value_is_ignored() {
        assert_eq!(current_value::<String>(None, 0), None);
        assert_eq!(current_value::<i64>(cached(0), 0), None);
    }
}
