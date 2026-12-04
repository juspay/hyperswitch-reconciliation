use async_bb8_diesel::AsyncRunQueryDsl;
use common_utils::chunking::chunked;
use diesel::{debug_query, pg::Pg};
use error_stack::ResultExt;
use recon_env::logging;

use crate::{
    connection::{ReadConnection, WriteConnection},
    errors::DatabaseError,
    query::generics,
    schema::transaction_flow,
    transaction_flow::{DieselTransactionFlow, TransactionFlowNew},
    StorageResult,
};

const TRANSACTION_FLOW_BATCH_CHUNK_SIZE: usize = 1000;

impl TransactionFlowNew {
    pub async fn insert(self, conn: &impl WriteConnection) -> StorageResult<DieselTransactionFlow> {
        generics::generic_insert(conn, self).await
    }

    pub async fn bulk_insert_chunked(
        conn: &impl WriteConnection,
        transaction_flows: Vec<Self>,
    ) -> StorageResult<Vec<DieselTransactionFlow>> {
        if transaction_flows.is_empty() {
            return Ok(Vec::new());
        }

        let transaction_flow_count = transaction_flows.len();

        conn.transaction(|conn| async move {
            let mut inserted_transaction_flows: Vec<DieselTransactionFlow> =
                Vec::with_capacity(transaction_flow_count);

            for (chunk_idx, chunk) in
                chunked(transaction_flows, TRANSACTION_FLOW_BATCH_CHUNK_SIZE).enumerate()
            {
                let chunk_len = chunk.len();
                let query = diesel::insert_into(transaction_flow::table).values(chunk);
                logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

                let rows: Vec<DieselTransactionFlow> =
                    generics::db_metrics::track_database_call::<transaction_flow::table, _, _>(
                        query.get_results_async(conn.inner()),
                        generics::db_metrics::DatabaseOperation::Insert,
                    )
                    .await
                    .map_err(|e| {
                        logging::error!(
                            "Error while inserting transaction flow chunk (chunk_idx={chunk_idx}, chunk_len={chunk_len}, total={transaction_flow_count}): {e:?}",
                        );
                        DatabaseError::Others
                    })?;

                inserted_transaction_flows.extend(rows);
            }

            Result::<_, DatabaseError>::Ok(inserted_transaction_flows)
        })
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!(
                "Transaction failed while bulk inserting {transaction_flow_count} transaction flows"
            )
        })
    }
}
