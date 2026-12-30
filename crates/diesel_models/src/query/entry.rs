use std::collections::HashMap;

use async_bb8_diesel::AsyncRunQueryDsl;
use common_utils::{chunking::chunked, date_time};
use diesel::{debug_query, dsl::exists, pg::Pg, prelude::*};
use error_stack::{Report, ResultExt};
use recon_env::logging;

use crate::{
    connection::{ReadConnection, WriteConnection},
    entry::{Entry, EntryNew, EntryPage, EntryUpdateInternal, ExpectedEntryUpdateInternal},
    errors::DatabaseError,
    query::{account_balance::AccountBalanceAccumulator, generics},
    schema::{
        account,
        entry::{self, dsl},
    },
    search_duplicate::{SearchDuplicate, SearchDuplicateUpdate},
    StorageResult,
};

use common_enums::{
    BalanceDirection, DieselEntryLinkingStatus, EntryStatus, SearchDuplicateStatus,
};
use common_types::{
    entry::{EntryData, EntryDataV2, EntryListFilters, EntryListSortField, ListEntriesFilters},
    entry_linking::ListLinkingEntriesFilters,
    pagination::{CursorDirection, PaginationQuery},
    units::MinorUnit,
};

const ENTRY_BATCH_CHUNK_SIZE: usize = 1000;

fn search_duplicate_status_for(status: EntryStatus) -> SearchDuplicateStatus {
    match status {
        EntryStatus::Void | EntryStatus::Archived => SearchDuplicateStatus::Archived,
        EntryStatus::Expected
        | EntryStatus::Posted
        | EntryStatus::Matched
        | EntryStatus::Mismatched
        | EntryStatus::Pending => SearchDuplicateStatus::Active,
    }
}

impl EntryNew {
    /// Insert one entry and register its balance effect in `balances`. Writes nothing
    /// to the account table: the owner of the enclosing transaction must flush
    /// `balances` before commit.
    pub async fn insert_deferred(
        self,
        conn: &impl WriteConnection,
        balances: &mut AccountBalanceAccumulator,
    ) -> StorageResult<Entry> {
        let inserted_entry: Entry = generics::generic_insert(conn, self)
            .await
            .attach("Error inserting entry")?;

        balances.apply_entry(
            &inserted_entry.account_id,
            inserted_entry.balance_direction,
            inserted_entry.status,
            inserted_entry.amount,
        )?;

        if let Some(staging_entry_id) = inserted_entry.primary_staging_entry_id.as_deref() {
            SearchDuplicate::update_by_primary_staging_entry_id(
                conn,
                staging_entry_id,
                SearchDuplicateUpdate::StatusUpdate {
                    status: search_duplicate_status_for(inserted_entry.status),
                }
                .into(),
            )
            .await
            .attach("Error updating search duplicate status for new entry")?;
        }

        Ok(inserted_entry)
    }

    /// Insert one entry and apply its balance effect atomically.
    pub async fn insert(self, conn: &impl WriteConnection) -> StorageResult<Entry> {
        conn.transaction(|conn| async move {
            let mut balances = AccountBalanceAccumulator::new();

            let inserted_entry = self
                .insert_deferred(&conn, &mut balances)
                .await
                .map_err(|e| {
                    logging::error!("Error inserting entry: {:?}", e);
                    *e.current_context()
                })?;

            balances.flush(&conn).await.map_err(|e| {
                logging::error!("Error updating account balance for new entry: {:?}", e);
                *e.current_context()
            })?;

            Result::<_, DatabaseError>::Ok(inserted_entry)
        })
        .await
        .change_context(DatabaseError::Others)
        .attach("Transaction failed while inserting entry and updating account balance")
    }

    /// Insert entries in chunks and register their balance effects in `balances`.
    /// Writes nothing to the account table: the owner of the enclosing transaction
    /// must flush `balances` before commit.
    pub async fn batch_insert_chunked_deferred(
        conn: &impl WriteConnection,
        entries: Vec<Self>,
        balances: &mut AccountBalanceAccumulator,
    ) -> StorageResult<Vec<Entry>> {
        if entries.is_empty() {
            return Ok(Vec::new());
        }

        let entry_count = entries.len();
        let mut inserted_entries: Vec<Entry> = Vec::with_capacity(entry_count);

        for (chunk_idx, chunk) in chunked(entries, ENTRY_BATCH_CHUNK_SIZE).enumerate() {
            let chunk_len = chunk.len();
            let query = diesel::insert_into(entry::table).values(chunk);
            logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

            let rows: Vec<Entry> = generics::db_metrics::track_database_call::<entry::table, _, _>(
                query.get_results_async(conn.inner()),
                generics::db_metrics::DatabaseOperation::Insert,
            )
            .await
            .map_err(|error| Report::new(DatabaseError::from(error)))
            .attach_with(|| {
                format!(
                    "Error while inserting entry chunk (chunk_idx={chunk_idx}, chunk_len={chunk_len}, total={entry_count})"
                )
            })?;

            inserted_entries.extend(rows);
        }

        for entry in &inserted_entries {
            balances.apply_entry(
                &entry.account_id,
                entry.balance_direction,
                entry.status,
                entry.amount,
            )?;
        }

        // Reactivate search duplicates
        let mut staging_entry_ids_by_status: HashMap<SearchDuplicateStatus, Vec<String>> =
            HashMap::new();
        for entry in &inserted_entries {
            if let Some(staging_entry_id) = &entry.primary_staging_entry_id {
                staging_entry_ids_by_status
                    .entry(search_duplicate_status_for(entry.status))
                    .or_default()
                    .push(staging_entry_id.clone());
            }
        }
        for (status, staging_entry_ids) in staging_entry_ids_by_status {
            SearchDuplicate::update_status_by_primary_staging_entry_ids(
                conn,
                staging_entry_ids,
                status,
            )
            .await
            .attach("Error updating search duplicates for batch insert")?;
        }

        Ok(inserted_entries)
    }
}

impl Entry {
    pub async fn list_by_primary_ids_and_profile(
        conn: &impl ReadConnection,
        ids: &[String],
        profile_id: &str,
        limit: Option<i64>,
    ) -> StorageResult<Vec<Self>> {
        let mut query = entry::table
            .inner_join(account::table.on(entry::account_id.eq(account::id)))
            .filter(account::profile_id.eq(profile_id.to_owned()))
            .select(entry::all_columns)
            .filter(entry::id.eq_any(ids.to_vec()))
            .into_boxed();

        if let Some(limit) = limit {
            query = query.limit(limit);
        }

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!("Error while finding entry rows for profile_id: {profile_id} and ids: {ids:?}")
        })
    }

    pub async fn list_by_profile_id_and_linking_filters(
        conn: &impl ReadConnection,
        profile_id: &str,
        linking_filters: ListLinkingEntriesFilters,
        limit: Option<i64>,
    ) -> StorageResult<Vec<Self>> {
        let mut query = entry::table
            .inner_join(account::table.on(entry::account_id.eq(account::id)))
            .filter(account::profile_id.eq(profile_id.to_owned()))
            .select(entry::all_columns)
            .order((entry::created_at.asc(), entry::id.asc()))
            .into_boxed();

        if let Some(linking_status) = linking_filters.linking_status {
            query = query.filter(entry::linking_status.eq_any(linking_status));
        }

        if let Some(account_id) = linking_filters.account_id {
            query = query.filter(entry::account_id.eq(account_id));
        }

        if let Some(limit) = limit {
            query = query.limit(limit);
        }

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| format!("Error while listing entry rows for profile_id: {profile_id}"))
    }

    pub async fn update_by_id(
        conn: &impl WriteConnection,
        entry_id: &str,
        entry_update: EntryUpdateInternal,
    ) -> StorageResult<Self> {
        generics::generic_update_with_unique_predicate_get_result::<entry::table, _, _, _>(
            conn,
            dsl::id.eq(entry_id.to_owned()),
            entry_update,
        )
        .await
        .attach_with(|| format!("Error while updating entry for entry_id: {entry_id}"))
    }

    pub async fn find_by_entry_id(
        conn: &impl ReadConnection,
        entry_id: String,
    ) -> StorageResult<Self> {
        generics::generic_find_by_id::<entry::table, _, _>(conn, entry_id).await
    }

    pub async fn list_by_account_id(
        conn: &impl ReadConnection,
        account_id: &str,
        filters: ListEntriesFilters,
    ) -> StorageResult<Vec<Self>> {
        let mut query = dsl::entry
            .filter(dsl::account_id.eq(account_id.to_owned()))
            .into_boxed();

        if let Some(status) = filters.status {
            query = query.filter(dsl::status.eq_any(status));
        }

        if let Some(entry_type) = filters.entry_type {
            query = query.filter(dsl::balance_direction.eq_any(entry_type));
        }

        if let Some(time_range) = filters.time_range {
            query = query.filter(dsl::effective_at.ge(time_range.start_time));

            if let Some(end_time) = time_range.end_time {
                query = query.filter(dsl::effective_at.le(end_time));
            }
        }

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        match generics::db_metrics::track_database_call::<entry::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        {
            Ok(value) => Ok(value),
            Err(err) => match err {
                diesel::result::Error::NotFound => {
                    Err(Report::new(err)).change_context(DatabaseError::NotFound)
                }
                _ => Err(Report::new(err)).change_context(DatabaseError::Others),
            },
        }
        .attach_with(|| format!("Error while listing entries for account_id: {account_id}"))
    }

    pub async fn list_by_transaction_id_and_version(
        conn: &impl ReadConnection,
        transaction_id: &str,
        version: Option<i32>,
    ) -> StorageResult<Vec<Self>> {
        let mut query = dsl::entry
            .filter(dsl::logical_transaction_id.eq(transaction_id.to_owned()))
            .into_boxed();

        if let Some(version) = version {
            query = query.filter(dsl::transaction_version.eq(version));
        }

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        match generics::db_metrics::track_database_call::<entry::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        {
            Ok(value) => Ok(value),
            Err(err) => match err {
                diesel::result::Error::NotFound => {
                    Err(Report::new(err)).change_context(DatabaseError::NotFound)
                }
                _ => Err(Report::new(err)).change_context(DatabaseError::Others),
            },
        }
        .attach_with(|| format!("Error while listing entries for transaction_id: {transaction_id}"))
    }

    pub async fn list_paginated(
        conn: &impl ReadConnection,
        filters: EntryListFilters,
        pagination: PaginationQuery<EntryListSortField>,
    ) -> StorageResult<EntryPage> {
        let logical_transaction_id = filters.logical_transaction_id;

        let mut query = dsl::entry
            .filter(dsl::logical_transaction_id.eq(logical_transaction_id.clone()))
            .filter(dsl::transaction_version.eq(filters.version))
            .into_boxed();

        if let Some(account_ids) = filters.account_ids {
            query = query.filter(dsl::account_id.eq_any(account_ids));
        }

        if let Some(entry_type) = filters.entry_type {
            query = query.filter(dsl::balance_direction.eq(entry_type));
        }

        if let Some(currency) = filters.currency {
            query = query.filter(dsl::currency.eq_any(currency));
        }

        if let Some(status) = filters.status {
            query = query.filter(dsl::status.eq_any(status));
        }

        if let Some(time_range) = filters.time_range {
            query = query.filter(dsl::effective_at.ge(time_range.start_time));

            if let Some(end_time) = time_range.end_time {
                query = query.filter(dsl::effective_at.le(end_time));
            }
        }

        if let Some(staging_entry_ids) = filters.staging_entry_ids {
            query = query.filter(dsl::primary_staging_entry_id.eq_any(staging_entry_ids));
        }

        if let Some(transformation_config_ids) = filters.transformation_config_ids {
            query = query.filter(dsl::transformation_config_id.eq_any(transformation_config_ids));
        }

        if let Some(order_ids) = filters.order_ids {
            query = query.filter(dsl::entry_identifier.eq_any(order_ids));
        }

        let ascending = pagination.ascending();

        query = match &pagination.sort_by {
            EntryListSortField::Id { id } => {
                if let Some(cursor_id) = id {
                    query = if ascending {
                        query.filter(dsl::id.gt(cursor_id.clone()))
                    } else {
                        query.filter(dsl::id.lt(cursor_id.clone()))
                    };
                }

                if ascending {
                    query.order(dsl::id.asc())
                } else {
                    query.order(dsl::id.desc())
                }
            }
            EntryListSortField::EffectiveAt { cursor_value } => {
                if let Some(cursor) = cursor_value {
                    query = if ascending {
                        query.filter(
                            dsl::effective_at
                                .gt(cursor.effective_at)
                                .or(dsl::effective_at
                                    .eq(cursor.effective_at)
                                    .and(dsl::id.gt(cursor.id.clone()))),
                        )
                    } else {
                        query.filter(
                            dsl::effective_at
                                .lt(cursor.effective_at)
                                .or(dsl::effective_at
                                    .eq(cursor.effective_at)
                                    .and(dsl::id.lt(cursor.id.clone()))),
                        )
                    };
                }

                if ascending {
                    query.order((dsl::effective_at.asc(), dsl::id.asc()))
                } else {
                    query.order((dsl::effective_at.desc(), dsl::id.desc()))
                }
            }
        };

        query = query.limit(i64::from(pagination.fetch_limit + 1));

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        let mut entries: Vec<Self> =
            generics::db_metrics::track_database_call::<entry::table, _, _>(
                query.get_results_async(conn.inner()),
                generics::db_metrics::DatabaseOperation::Filter,
            )
            .await
            .change_context(DatabaseError::Others)
            .attach_with(|| {
                format!(
                    "Error while listing entries for logical_transaction_id: {logical_transaction_id}"
                )
            })?;

        let request_limit = usize::from(pagination.fetch_limit);
        let has_more = entries.len() > request_limit;
        if has_more {
            entries.truncate(request_limit);
        }

        if matches!(pagination.direction, CursorDirection::Previous) {
            entries.reverse();
        }

        Ok(EntryPage { entries, has_more })
    }

    pub async fn list_expected_by_transaction_id_version_and_account(
        conn: &impl ReadConnection,
        transaction_id: &str,
        version: i32,
        account_id: &str,
    ) -> StorageResult<Vec<Self>> {
        let query = dsl::entry
            .filter(dsl::logical_transaction_id.eq(transaction_id.to_owned()))
            .filter(dsl::transaction_version.eq(version))
            .filter(dsl::account_id.eq(account_id.to_owned()))
            .filter(dsl::status.eq(EntryStatus::Expected));

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!(
                "Error while listing expected entries for transaction_id: {transaction_id}, version: {version}, account_id: {account_id}"
            )
        })
    }

    pub async fn find_first_pending_source_by_transaction_id_and_version(
        conn: &impl ReadConnection,
        transaction_id: &str,
        version: i32,
        source_account_id: &str,
    ) -> StorageResult<Self> {
        let query = dsl::entry
            .filter(dsl::logical_transaction_id.eq(transaction_id.to_owned()))
            .filter(dsl::transaction_version.eq(version))
            .filter(dsl::account_id.eq(source_account_id.to_owned()))
            .filter(dsl::status.eq(EntryStatus::Pending))
            .order((dsl::effective_at.asc(), dsl::id.asc()))
            .limit(1);

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        let result: Self = generics::db_metrics::track_database_call::<entry::table, _, _>(
            query.get_result_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!(
                "Error while finding first pending source entry for transaction_id: {transaction_id}, version: {version}, source_account_id: {source_account_id}",
            )
        })?;

        Ok(result)
    }

    /// Replace an Expected entry's amount after a source append and register the
    /// resulting balance change in `balances`. Writes nothing to the account table.
    pub async fn update_expected_for_source_append_deferred(
        conn: &impl WriteConnection,
        current: &Self,
        update: ExpectedEntryUpdateInternal,
        balances: &mut AccountBalanceAccumulator,
    ) -> StorageResult<Self> {
        balances.reverse_entry(
            &current.account_id,
            current.balance_direction,
            EntryStatus::Expected,
            current.amount,
        )?;

        let updated =
            generics::generic_update_with_unique_predicate_get_result::<entry::table, _, _, Self>(
                conn,
                dsl::id
                    .eq(current.id.clone())
                    .and(dsl::status.eq(EntryStatus::Expected)),
                update,
            )
            .await
            .attach_with(|| {
                format!(
                    "Error while updating expected entry after source append: {}",
                    current.id
                )
            })?;

        balances.apply_entry(
            &updated.account_id,
            updated.balance_direction,
            EntryStatus::Expected,
            updated.amount,
        )?;

        Ok(updated)
    }

    /// Archive entries and register the reversal of their balance effects in `balances`.
    /// Writes nothing to the account table. Fails if any of them is already archived.
    pub async fn discard_entries_deferred(
        conn: &impl WriteConnection,
        entries: &[Self],
        balances: &mut AccountBalanceAccumulator,
    ) -> StorageResult<()> {
        let now = date_time::now();
        let mut entry_ids_by_status: HashMap<EntryStatus, Vec<String>> = HashMap::new();
        for entry in entries {
            entry_ids_by_status
                .entry((&entry.data).into())
                .or_default()
                .push(entry.id.clone());
        }

        for (original_status, entry_ids) in entry_ids_by_status {
            for ids in chunked(entry_ids, ENTRY_BATCH_CHUNK_SIZE) {
                let expected_count = ids.len();
                let query = diesel::update(
                    dsl::entry
                        .filter(dsl::id.eq_any(ids))
                        .filter(dsl::status.ne(EntryStatus::Archived)),
                )
                .set((
                    dsl::status.eq(EntryStatus::Archived),
                    dsl::data.eq(EntryData::V2(EntryDataV2::Archived)),
                    dsl::discarded_at.eq(Some(now)),
                    dsl::discarded_status.eq(Some(original_status)),
                    dsl::discarded_data.eq(dsl::data.nullable()),
                    dsl::last_modified_at.eq(now),
                ))
                .returning((dsl::account_id, dsl::balance_direction, dsl::amount));

                let discarded_entries: Vec<(String, BalanceDirection, MinorUnit)> =
                    generics::db_metrics::track_database_call::<entry::table, _, _>(
                        query.get_results_async(conn.inner()),
                        generics::db_metrics::DatabaseOperation::UpdateWithResults,
                    )
                    .await
                    .map_err(|error| Report::new(DatabaseError::from(error)))
                    .attach_with(|| {
                        format!("Error while archiving {expected_count} {original_status} entries")
                    })?;

                if discarded_entries.len() != expected_count {
                    return Err(Report::new(DatabaseError::NotFound).attach(format!(
                        "Archived {} of {expected_count} {original_status} entries",
                        discarded_entries.len()
                    )));
                }

                for (account_id, balance_direction, amount) in discarded_entries {
                    balances.reverse_entry(
                        &account_id,
                        balance_direction,
                        original_status,
                        amount,
                    )?;
                }
            }
        }

        Ok(())
    }

    pub async fn list_entries_by_ids(
        conn: &impl ReadConnection,
        entry_ids: Vec<String>,
    ) -> StorageResult<Vec<Self>> {
        if entry_ids.is_empty() {
            return Ok(Vec::new());
        }

        let query = dsl::entry.filter(dsl::id.eq_any(entry_ids.clone()));

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| format!("Error while listing entries by IDs: {entry_ids:?}"))
    }

    pub async fn count_linking_pending_by_account_ids(
        conn: &impl ReadConnection,
        account_ids: &[String],
    ) -> StorageResult<i64> {
        let query = dsl::entry
            .filter(dsl::account_id.eq_any(account_ids.to_vec()))
            .filter(dsl::linking_status.eq(DieselEntryLinkingStatus::Pending))
            .count();

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry::table, _, _>(
            query.get_result_async::<i64>(conn.inner()),
            generics::db_metrics::DatabaseOperation::Count,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!("Error while counting linking pending entries for account_ids: {account_ids:?}")
        })
    }

    pub async fn find_oldest_linking_pending(
        conn: &impl ReadConnection,
    ) -> StorageResult<Option<Self>> {
        let query = dsl::entry
            .filter(dsl::linking_status.eq(DieselEntryLinkingStatus::Pending))
            .order(dsl::created_at.asc())
            .limit(1);

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry::table, _, _>(
            query.get_result_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .optional()
        .change_context(DatabaseError::Others)
        .attach("Error while finding the oldest entry pending linking")
    }

    pub async fn find_oldest_linking_pending_by_account_id(
        conn: &impl ReadConnection,
        account_id: &str,
    ) -> StorageResult<Option<Self>> {
        let query = dsl::entry
            .filter(dsl::account_id.eq(account_id.to_owned()))
            .filter(dsl::linking_status.eq(DieselEntryLinkingStatus::Pending))
            .order(dsl::created_at.asc())
            .limit(1);

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry::table, _, _>(
            query.get_result_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .optional()
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!("Error while finding the oldest entry pending linking of account {account_id}")
        })
    }

    pub async fn list_account_ids_with_linking_pending(
        conn: &impl ReadConnection,
    ) -> StorageResult<Vec<String>> {
        let linking_pending_entries = dsl::entry
            .filter(dsl::account_id.eq(account::id))
            .filter(dsl::linking_status.eq(DieselEntryLinkingStatus::Pending));

        let query = account::table
            .filter(exists(linking_pending_entries))
            .select(account::id);

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach("Error while listing accounts with entries pending linking")
    }
}
