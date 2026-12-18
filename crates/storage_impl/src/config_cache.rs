//! Short-lived in-process cache for configuration rows that every processed entry reads again.
//!
//! The processors read the same transformation config and metadata schema for every entry. A
//! write through this process clears the cache at once; a write by another process becomes visible
//! after at most `TIME_TO_LIVE`.

use std::{
    collections::HashMap,
    future::Future,
    sync::Mutex,
    time::{Duration, Instant},
};

use diesel_models::{
    account::Account, flow_config::FlowConfig,
    link_config::LinkConfig, metadata_schema::MetadataSchema, recon_rule::ReconRule,
    recon_rule_account::ReconRuleAccount, transformation_config::TransformationConfig,
    StorageResult,
};

const TIME_TO_LIVE: Duration = Duration::from_secs(30);

pub struct ConfigCache<T> {
    rows: Mutex<Option<HashMap<String, (Instant, T)>>>,
}

impl<T: Clone> ConfigCache<T> {
    const fn new() -> Self {
        Self { rows: Mutex::new(None) }
    }

    fn fresh(&self, key: &str) -> Option<T> {
        let rows = self.rows.lock().ok()?;
        rows.as_ref()?
            .get(key)
            .filter(|(stored_at, _)| stored_at.elapsed() < TIME_TO_LIVE)
            .map(|(_, row)| row.clone())
    }

    /// `key` must identify the query completely, every argument included.
    pub async fn get_or_load<F>(&self, key: String, load: F) -> StorageResult<T>
    where
        F: Future<Output = StorageResult<T>>,
    {
        if let Some(row) = self.fresh(&key) {
            return Ok(row);
        }
        let row = load.await?;
        if let Ok(mut rows) = self.rows.lock() {
            rows.get_or_insert_with(HashMap::new)
                .insert(key, (Instant::now(), row.clone()));
        }
        Ok(row)
    }

    pub fn clear(&self) {
        if let Ok(mut rows) = self.rows.lock() {
            *rows = None;
        }
    }
}

pub static TRANSFORMATION_CONFIGS: ConfigCache<TransformationConfig> = ConfigCache::new();
pub static METADATA_SCHEMAS: ConfigCache<MetadataSchema> = ConfigCache::new();
pub static ACTIVE_LINK_CONFIGS: ConfigCache<Vec<LinkConfig>> = ConfigCache::new();
pub static ACCOUNT_CONFIGURATIONS: ConfigCache<Account> = ConfigCache::new();
pub static FLOW_CONFIG_LISTS: ConfigCache<Vec<FlowConfig>> = ConfigCache::new();
pub static TRANSFORMATION_CONFIG_LISTS: ConfigCache<Vec<TransformationConfig>> = ConfigCache::new();
pub static METADATA_SCHEMA_LISTS: ConfigCache<Vec<MetadataSchema>> = ConfigCache::new();
pub static RECON_RULE_LISTS: ConfigCache<Vec<ReconRule>> = ConfigCache::new();
pub static RECON_RULE_ACCOUNT_LISTS: ConfigCache<Vec<ReconRuleAccount>> = ConfigCache::new();

/// Called by every write to a cached configuration table: configs refer to each other, so a write
/// to one may change what a cached list of another means.
pub fn clear_all() {
    FLOW_CONFIG_LISTS.clear();
    ACCOUNT_CONFIGURATIONS.clear();
    TRANSFORMATION_CONFIGS.clear();
    METADATA_SCHEMAS.clear();
    ACTIVE_LINK_CONFIGS.clear();
    TRANSFORMATION_CONFIG_LISTS.clear();
    METADATA_SCHEMA_LISTS.clear();
    RECON_RULE_LISTS.clear();
    RECON_RULE_ACCOUNT_LISTS.clear();
}
