use async_trait::async_trait;
use common_types::flow::ListFlowConfigsFilters;
use diesel_models::{
    flow_config::{FlowConfig, FlowConfigNew, FlowConfigUpdate},
    StorageResult,
};

use crate::Store;

#[async_trait]
pub trait FlowConfigReadInterface {
    async fn list_flow_configs_by_profile_id(
        &self,
        profile_id: &str,
        filters: ListFlowConfigsFilters,
    ) -> StorageResult<Vec<FlowConfig>>;

    async fn find_flow_config_by_profile_id_and_flow_config_id(
        &self,
        profile_id: &str,
        flow_config_id: &str,
    ) -> StorageResult<FlowConfig>;
}

#[async_trait]
pub trait FlowConfigWriteInterface {
    async fn insert_flow_config(&self, flow_config: FlowConfigNew) -> StorageResult<FlowConfig>;

    async fn update_flow_config_by_profile_id_and_flow_config_id(
        &self,
        profile_id: &str,
        flow_config_id: &str,
        update: FlowConfigUpdate,
    ) -> StorageResult<FlowConfig>;
}

#[async_trait]
impl FlowConfigReadInterface for Store {
    async fn list_flow_configs_by_profile_id(
        &self,
        profile_id: &str,
        filters: ListFlowConfigsFilters,
    ) -> StorageResult<Vec<FlowConfig>> {
        crate::config_cache::FLOW_CONFIG_LISTS
            .get_or_load(format!("{profile_id}|{filters:?}"), async {
                let conn = self.read_conn().await?;
                FlowConfig::list_by_profile_id(&conn, profile_id, filters).await
            })
            .await
    }

    async fn find_flow_config_by_profile_id_and_flow_config_id(
        &self,
        profile_id: &str,
        flow_config_id: &str,
    ) -> StorageResult<FlowConfig> {
        let conn = self.read_conn().await?;
        FlowConfig::find_by_profile_id_and_flow_config_id(&conn, profile_id, flow_config_id).await
    }
}

#[async_trait]
impl FlowConfigWriteInterface for Store {
    async fn insert_flow_config(&self, flow_config: FlowConfigNew) -> StorageResult<FlowConfig> {
        crate::config_cache::clear_all();
        let conn = self.write_conn().await?;
        flow_config.insert(&conn).await
    }

    async fn update_flow_config_by_profile_id_and_flow_config_id(
        &self,
        profile_id: &str,
        flow_config_id: &str,
        update: FlowConfigUpdate,
    ) -> StorageResult<FlowConfig> {
        crate::config_cache::clear_all();
        let conn = self.write_conn().await?;
        FlowConfig::update_by_profile_id_and_flow_config_id(
            &conn,
            profile_id,
            flow_config_id,
            update.into(),
        )
        .await
    }
}
