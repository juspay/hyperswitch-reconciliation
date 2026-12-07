use async_trait::async_trait;
use diesel_models::{
    transaction_flow::{DieselTransactionFlow, TransactionFlowNew},
    StorageResult,
};

use crate::Store;

#[async_trait]
pub trait TransactionFlowReadInterface {
    async fn list_transaction_flows_by_config_and_anchors(
        &self,
        flow_config_id: &str,
        anchor_transaction_ids: &[String],
    ) -> StorageResult<Vec<DieselTransactionFlow>>;
}

#[async_trait]
pub trait TransactionFlowWriteInterface {
    async fn insert_transaction_flow(
        &self,
        transaction_flow: TransactionFlowNew,
    ) -> StorageResult<DieselTransactionFlow>;
}

#[async_trait]
impl TransactionFlowReadInterface for Store {
    async fn list_transaction_flows_by_config_and_anchors(
        &self,
        flow_config_id: &str,
        anchor_transaction_ids: &[String],
    ) -> StorageResult<Vec<DieselTransactionFlow>> {
        let conn = self.read_conn().await?;
        DieselTransactionFlow::list_by_config_and_anchors(
            &conn,
            flow_config_id,
            anchor_transaction_ids,
        )
        .await
    }
}

#[async_trait]
impl TransactionFlowWriteInterface for Store {
    async fn insert_transaction_flow(
        &self,
        transaction_flow: TransactionFlowNew,
    ) -> StorageResult<DieselTransactionFlow> {
        let conn = self.write_conn().await?;
        transaction_flow.insert(&conn).await
    }
}
