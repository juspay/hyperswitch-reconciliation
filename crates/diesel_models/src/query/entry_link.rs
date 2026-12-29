use async_bb8_diesel::AsyncRunQueryDsl;
use common_enums::DieselEntryLinkFlowStatus;
use common_types::flow::ListFlowEntryLinksFilters;
use common_utils::chunking::chunked;
use diesel::{debug_query, dsl::exists, pg::Pg, prelude::*};
use error_stack::ResultExt;
use recon_env::logging;

use crate::{
    connection::{ReadConnection, WriteConnection},
    entry::Entry,
    entry_link::{
        EntryLink, EntryLinkNew, EntryLinkUpdateInternal, TransactionEdgeRow, WalkDirection,
    },
    errors::DatabaseError,
    query::generics,
    schema::{business_profile, entry, entry_link},
    StorageResult,
};

const ENTRY_LINK_BATCH_CHUNK_SIZE: usize = 1000;

impl EntryLink {
    pub async fn list_by_primary_ids_and_profile(
        conn: &impl ReadConnection,
        ids: &[String],
        profile_id: &str,
        limit: Option<i64>,
    ) -> StorageResult<Vec<Self>> {
        let mut query = entry_link::table
            .filter(entry_link::profile_id.eq(profile_id.to_owned()))
            .select(entry_link::all_columns)
            .filter(entry_link::id.eq_any(ids.to_vec()))
            .into_boxed();

        if let Some(limit) = limit {
            query = query.limit(limit);
        }

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry_link::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!(
                "Error while finding entry_link rows for profile_id: {profile_id} and ids: {ids:?}"
            )
        })
    }

    pub async fn list_flow_by_profile_id(
        conn: &impl ReadConnection,
        profile_id: &str,
        filters: ListFlowEntryLinksFilters,
        limit: Option<i64>,
    ) -> StorageResult<Vec<Self>> {
        let mut query = entry_link::table
            .filter(entry_link::profile_id.eq(profile_id.to_owned()))
            .select(entry_link::all_columns)
            .order((entry_link::created_at.asc(), entry_link::id.asc()))
            .into_boxed();

        if let Some(status) = filters.status {
            query = query.filter(entry_link::flow_status.eq_any(status));
        }

        if let Some(link_config_id) = filters.link_config_id {
            query = query.filter(entry_link::link_config_id.eq(link_config_id));
        }

        if let Some(limit) = limit {
            query = query.limit(limit);
        }

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry_link::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| format!("Error while listing entry_link rows for profile_id: {profile_id}"))
    }

    pub async fn list_linked_entries_by_entry_id_and_profile_id(
        conn: &impl ReadConnection,
        entry_id: &str,
        profile_id: &str,
    ) -> StorageResult<Vec<(Self, Entry)>> {
        let query = entry_link::table
            .inner_join(
                entry::table.on(entry_link::transaction_entry_id
                    .eq(entry_id.to_owned())
                    .and(entry_link::confirmation_entry_id.eq(entry::id))
                    .or(entry_link::confirmation_entry_id
                        .eq(entry_id.to_owned())
                        .and(entry_link::transaction_entry_id.eq(entry::id)))),
            )
            .filter(entry_link::profile_id.eq(profile_id.to_owned()))
            .order((entry_link::created_at.asc(), entry_link::id.asc()))
            .select((entry_link::all_columns, entry::all_columns));

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry_link::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!("Error while listing linked entries for entry_id: {entry_id}, profile_id: {profile_id}")
        })
    }

    pub async fn find_by_id(
        conn: &impl ReadConnection,
        entry_link_id: &str,
    ) -> StorageResult<Self> {
        generics::generic_find_by_id::<entry_link::table, _, _>(conn, entry_link_id.to_owned())
            .await
    }

    pub async fn find_by_profile_and_id(
        conn: &impl ReadConnection,
        profile_id: &str,
        entry_link_id: &str,
    ) -> StorageResult<Self> {
        let predicate = entry_link::profile_id
            .eq(profile_id.to_owned())
            .and(entry_link::id.eq(entry_link_id.to_owned()));

        generics::generic_find_one::<entry_link::table, _, _>(conn, predicate).await
    }

    pub async fn find_oldest_flow_pending(
        conn: &impl ReadConnection,
    ) -> StorageResult<Option<Self>> {
        let query = entry_link::table
            .filter(entry_link::flow_status.eq(DieselEntryLinkFlowStatus::Pending))
            .order(entry_link::created_at.asc())
            .limit(1);

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry_link::table, _, _>(
            query.get_result_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .optional()
        .change_context(DatabaseError::Others)
        .attach("Error while finding the oldest entry link pending flow processing")
    }

    pub async fn find_oldest_flow_pending_by_profile_id(
        conn: &impl ReadConnection,
        profile_id: &str,
    ) -> StorageResult<Option<Self>> {
        let query = entry_link::table
            .filter(entry_link::profile_id.eq(profile_id.to_owned()))
            .filter(entry_link::flow_status.eq(DieselEntryLinkFlowStatus::Pending))
            .order(entry_link::created_at.asc())
            .limit(1);

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry_link::table, _, _>(
            query.get_result_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .optional()
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!("Error while finding the oldest entry link pending flow processing of profile {profile_id}")
        })
    }

    pub async fn list_profile_ids_with_flow_pending(
        conn: &impl ReadConnection,
    ) -> StorageResult<Vec<String>> {
        let flow_pending_entry_links = entry_link::table
            .filter(entry_link::profile_id.eq(business_profile::profile_id))
            .filter(entry_link::flow_status.eq(DieselEntryLinkFlowStatus::Pending));

        let query = business_profile::table
            .filter(exists(flow_pending_entry_links))
            .select(business_profile::profile_id);

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry_link::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach("Error while listing profiles with entry links pending flow processing")
    }

    pub async fn count_flow_pending_by_profile_id(
        conn: &impl ReadConnection,
        profile_id: &str,
    ) -> StorageResult<i64> {
        let query = entry_link::table
            .filter(entry_link::profile_id.eq(profile_id.to_owned()))
            .filter(entry_link::flow_status.eq(DieselEntryLinkFlowStatus::Pending))
            .count();

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry_link::table, _, _>(
            query.get_result_async::<i64>(conn.inner()),
            generics::db_metrics::DatabaseOperation::Count,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!("Error while counting flow pending entry links for profile_id: {profile_id}")
        })
    }

    pub async fn list_transaction_edges(
        conn: &impl ReadConnection,
        transaction_ids: &[String],
        link_config_ids: &[String],
        direction: WalkDirection,
    ) -> StorageResult<Vec<TransactionEdgeRow>> {
        let (upstream_entry, downstream_entry) =
            diesel::alias!(entry as upstream_entry, entry as downstream_entry);

        let query = entry_link::table
            .inner_join(
                upstream_entry.on(upstream_entry
                    .field(entry::id)
                    .eq(entry_link::confirmation_entry_id)),
            )
            .inner_join(
                downstream_entry.on(downstream_entry
                    .field(entry::id)
                    .eq(entry_link::transaction_entry_id)),
            )
            .filter(entry_link::link_config_id.eq_any(link_config_ids.to_vec()))
            .select((
                upstream_entry.field(entry::logical_transaction_id),
                downstream_entry.field(entry::logical_transaction_id),
                entry_link::link_config_id,
            ))
            .distinct()
            .into_boxed();

        let query = match direction {
            WalkDirection::Upstream => query.filter(
                downstream_entry
                    .field(entry::logical_transaction_id)
                    .eq_any(transaction_ids.to_vec()),
            ),
            WalkDirection::Downstream => query.filter(
                upstream_entry
                    .field(entry::logical_transaction_id)
                    .eq_any(transaction_ids.to_vec()),
            ),
        };

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        let edges: Vec<(String, String, String)> =
            generics::db_metrics::track_database_call::<entry_link::table, _, _>(
                query.get_results_async(conn.inner()),
                generics::db_metrics::DatabaseOperation::Filter,
            )
            .await
            .change_context(DatabaseError::Others)
            .attach_with(|| {
                format!(
                    "Error while listing {direction:?} transaction edges for transaction_ids: {transaction_ids:?}"
                )
            })?;

        Ok(edges
            .into_iter()
            .map(
                |(upstream_transaction_id, downstream_transaction_id, link_config_id)| {
                    TransactionEdgeRow {
                        upstream_transaction_id,
                        downstream_transaction_id,
                        link_config_id,
                    }
                },
            )
            .collect())
    }

    pub async fn update_pending_flows(
        conn: &impl WriteConnection,
        profile_id: &str,
        link_config_id: Option<String>,
        limit: i64,
        update: EntryLinkUpdateInternal,
    ) -> StorageResult<Vec<String>> {
        let pending = entry_link::profile_id
            .eq(profile_id.to_owned())
            .and(entry_link::flow_status.eq(DieselEntryLinkFlowStatus::Pending));
        let mut ids = entry_link::table
            .filter(pending.clone())
            .limit(limit)
            .select(entry_link::id)
            .into_boxed();
        if let Some(config_id) = link_config_id {
            ids = ids.filter(entry_link::link_config_id.eq(config_id));
        }

        // Recheck pending on the write if another worker updated a selected row.
        let query = diesel::update(
            entry_link::table
                .filter(pending)
                .filter(entry_link::id.eq_any(ids)),
        )
        .set(update)
        .returning(entry_link::id);

        generics::db_metrics::track_database_call::<entry_link::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::UpdateWithResults,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach("Error while updating pending entry link flows")
    }

    pub async fn update_by_id(
        conn: &impl WriteConnection,
        entry_link_id: &str,
        entry_link_update: EntryLinkUpdateInternal,
    ) -> StorageResult<Self> {
        generics::generic_update_with_unique_predicate_get_result::<entry_link::table, _, _, _>(
            conn,
            entry_link::id.eq(entry_link_id.to_owned()),
            entry_link_update,
        )
        .await
        .attach_with(|| {
            format!("Error while updating entry link for entry_link_id: {entry_link_id}")
        })
    }
}

impl EntryLinkNew {
    pub async fn insert(self, conn: &impl WriteConnection) -> StorageResult<EntryLink> {
        generics::generic_insert(conn, self).await
    }

    pub async fn bulk_insert_chunked(
        conn: &impl WriteConnection,
        entry_links: Vec<Self>,
    ) -> StorageResult<Vec<EntryLink>> {
        if entry_links.is_empty() {
            return Ok(Vec::new());
        }

        let entry_link_count = entry_links.len();

        conn.transaction(|conn| async move {
            let mut inserted_entry_links: Vec<EntryLink> = Vec::with_capacity(entry_link_count);

            for (chunk_idx, chunk) in
                chunked(entry_links, ENTRY_LINK_BATCH_CHUNK_SIZE).enumerate()
            {
                let chunk_len = chunk.len();
                let query = diesel::insert_into(entry_link::table).values(chunk);
                logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

                let rows: Vec<EntryLink> =
                    generics::db_metrics::track_database_call::<entry_link::table, _, _>(
                        query.get_results_async(conn.inner()),
                        generics::db_metrics::DatabaseOperation::Insert,
                    )
                    .await
                    .map_err(|e| {
                        logging::error!(
                            "Error while inserting entry link chunk (chunk_idx={chunk_idx}, chunk_len={chunk_len}, total={entry_link_count}): {e:?}",
                        );
                        DatabaseError::Others
                    })?;

                inserted_entry_links.extend(rows);
            }

            Result::<_, DatabaseError>::Ok(inserted_entry_links)
        })
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!("Transaction failed while bulk inserting {entry_link_count} entry links")
        })
    }
}
