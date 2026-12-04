use async_trait::async_trait;
use diesel_models::{
    flow_config::{FlowConfig, FlowConfigNew},
    StorageResult,
};

use crate::Store;

#[async_trait]
pub trait FlowConfigWriteInterface {
    async fn insert_flow_config(&self, flow_config: FlowConfigNew) -> StorageResult<FlowConfig>;
}

#[async_trait]
impl FlowConfigWriteInterface for Store {
    async fn insert_flow_config(&self, flow_config: FlowConfigNew) -> StorageResult<FlowConfig> {
        let conn = self.write_conn().await?;
        flow_config.insert(&conn).await
    }
}
