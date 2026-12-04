use async_trait::async_trait;
use diesel_models::{
    flow_config::{FlowConfig, FlowConfigNew},
    StorageResult,
};

use crate::Store;

#[async_trait]
pub trait FlowConfigReadInterface {
    async fn list_active_flow_configs_by_profile_id(
        &self,
        profile_id: &str,
    ) -> StorageResult<Vec<FlowConfig>>;
}

#[async_trait]
pub trait FlowConfigWriteInterface {
    async fn insert_flow_config(&self, flow_config: FlowConfigNew) -> StorageResult<FlowConfig>;
}

#[async_trait]
impl FlowConfigReadInterface for Store {
    async fn list_active_flow_configs_by_profile_id(
        &self,
        profile_id: &str,
    ) -> StorageResult<Vec<FlowConfig>> {
        let conn = self.read_conn().await?;
        FlowConfig::list_active_by_profile_id(&conn, profile_id).await
    }
}

#[async_trait]
impl FlowConfigWriteInterface for Store {
    async fn insert_flow_config(&self, flow_config: FlowConfigNew) -> StorageResult<FlowConfig> {
        let conn = self.write_conn().await?;
        flow_config.insert(&conn).await
    }
}
