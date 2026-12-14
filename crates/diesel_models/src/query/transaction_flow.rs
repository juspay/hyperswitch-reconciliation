use async_bb8_diesel::AsyncRunQueryDsl;
use common_utils::chunking::chunked;
use diesel::{debug_query, pg::Pg, prelude::*};
use error_stack::ResultExt;
use recon_env::logging;

use crate::{
    connection::{ReadConnection, WriteConnection},
    errors::DatabaseError,
    query::generics,
    schema::transaction_flow,
    transaction_flow::{TransactionFlow, TransactionFlowNew, TransactionFlowUpdateInternal},
    StorageResult,
};

const TRANSACTION_FLOW_BATCH_CHUNK_SIZE: usize = 1000;

impl TransactionFlow {
    pub async fn list_by_flow_config_id(
        conn: &impl ReadConnection,
        flow_config_id: &str,
    ) -> StorageResult<Vec<Self>> {
        let query = transaction_flow::table
            .filter(transaction_flow::flow_config_id.eq(flow_config_id.to_owned()))
            .order((
                transaction_flow::created_at.asc(),
                transaction_flow::id.asc(),
            ));

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<transaction_flow::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!("Error while listing transaction flows for flow_config_id: {flow_config_id}")
        })
    }

    pub async fn list_by_config_and_anchors(
        conn: &impl ReadConnection,
        flow_config_id: &str,
        anchor_transaction_ids: &[String],
    ) -> StorageResult<Vec<Self>> {
        let query = transaction_flow::table
            .filter(transaction_flow::flow_config_id.eq(flow_config_id.to_owned()))
            .filter(transaction_flow::anchor_transaction_id.eq_any(anchor_transaction_ids.to_vec()))
            .order((
                transaction_flow::created_at.asc(),
                transaction_flow::id.asc(),
            ));

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<transaction_flow::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!(
                "Error while listing transaction flows for flow_config_id: {flow_config_id} and anchor_transaction_ids: {anchor_transaction_ids:?}"
            )
        })
    }

    pub async fn update_by_id(
        conn: &impl WriteConnection,
        transaction_flow_id: &str,
        transaction_flow_update: TransactionFlowUpdateInternal,
    ) -> StorageResult<Self> {
        generics::generic_update_with_unique_predicate_get_result::<
            transaction_flow::table,
            _,
            _,
            _,
        >(
            conn,
            transaction_flow::id.eq(transaction_flow_id.to_owned()),
            transaction_flow_update,
        )
        .await
        .attach_with(|| {
            format!(
                "Error while updating transaction flow for transaction_flow_id: {transaction_flow_id}"
            )
        })
    }
}

impl TransactionFlowNew {
    pub async fn insert(self, conn: &impl WriteConnection) -> StorageResult<TransactionFlow> {
        generics::generic_insert(conn, self).await
    }

    pub async fn bulk_insert_chunked(
        conn: &impl WriteConnection,
        transaction_flows: Vec<Self>,
    ) -> StorageResult<Vec<TransactionFlow>> {
        if transaction_flows.is_empty() {
            return Ok(Vec::new());
        }

        let transaction_flow_count = transaction_flows.len();

        conn.transaction(|conn| async move {
            let mut inserted_transaction_flows: Vec<TransactionFlow> =
                Vec::with_capacity(transaction_flow_count);

            for (chunk_idx, chunk) in
                chunked(transaction_flows, TRANSACTION_FLOW_BATCH_CHUNK_SIZE).enumerate()
            {
                let chunk_len = chunk.len();
                let query = diesel::insert_into(transaction_flow::table).values(chunk);
                logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

                let rows: Vec<TransactionFlow> =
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
