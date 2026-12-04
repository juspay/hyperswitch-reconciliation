use crate::{
    connection::WriteConnection,
    flow_config::{FlowConfig, FlowConfigNew},
    query::generics,
    StorageResult,
};

impl FlowConfigNew {
    pub async fn insert(self, conn: &impl WriteConnection) -> StorageResult<FlowConfig> {
        generics::generic_insert(conn, self).await
    }
}
