use async_trait::async_trait;
use diesel_models::{
    transaction_flow::{DieselTransactionFlow, TransactionFlowNew},
    StorageResult,
};

use crate::Store;

#[async_trait]
pub trait TransactionFlowWriteInterface {
    async fn insert_transaction_flow(
        &self,
        transaction_flow: TransactionFlowNew,
    ) -> StorageResult<DieselTransactionFlow>;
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
