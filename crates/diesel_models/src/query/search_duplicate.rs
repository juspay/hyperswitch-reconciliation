use std::collections::BTreeSet;

use async_bb8_diesel::AsyncRunQueryDsl;
use common_enums::SearchDuplicateStatus;
use common_utils::chunking::chunked;
use diesel::{debug_query, pg::Pg, prelude::*};
use error_stack::{Report, ResultExt};
use recon_env::logging;

use crate::{
    connection::{ReadConnection, WriteConnection},
    errors,
    query::generics,
    schema::search_duplicate::{self, dsl},
    search_duplicate::{
        SearchDuplicate, SearchDuplicateNew, SearchDuplicateUpdate, SearchDuplicateUpdateInternal,
    },
    StorageResult,
};

const SEARCH_DUPLICATE_UPDATE_CHUNK_SIZE: usize = 1000;

impl SearchDuplicate {
    pub async fn find_by_id(
        conn: &impl ReadConnection,
        search_duplicate_id: String,
    ) -> StorageResult<Self> {
        generics::generic_find_by_id::<search_duplicate::table, _, _>(conn, search_duplicate_id)
            .await
    }

    pub async fn list_by_staging_entry_id(
        conn: &impl ReadConnection,
        staging_entry_id: &str,
        status_filter: Option<SearchDuplicateStatus>,
    ) -> StorageResult<Vec<Self>> {
        let mut query = dsl::search_duplicate
            .filter(dsl::logical_staging_entry_id.eq(staging_entry_id.to_owned()))
            .into_boxed();

        if let Some(status) = status_filter {
            query = query.filter(dsl::status.eq(status));
        }

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<search_duplicate::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(errors::DatabaseError::Others)
        .attach_with(|| {
            format!(
                "Error while listing search duplicates for staging_entry_id: {staging_entry_id}"
            )
        })
    }

    pub async fn list_by_transformation_id_field_path_hashed_field_value(
        conn: &impl ReadConnection,
        transformation_id: &str,
        field_path: &str,
        hashed_field_value: &str,
        status_filter: Option<SearchDuplicateStatus>,
    ) -> StorageResult<Vec<Self>> {
        let mut query = dsl::search_duplicate
            .filter(dsl::transformation_config_id.eq(transformation_id.to_owned()))
            .filter(dsl::field_path.eq(field_path.to_owned()))
            .filter(dsl::hashed_field_value.eq(hashed_field_value.to_owned()))
            .into_boxed();

        if let Some(status) = status_filter {
            query = query.filter(dsl::status.eq(status));
        }

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<search_duplicate::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(errors::DatabaseError::Others)
        .attach_with(|| {
            format!(
                "Error while listing search duplicates for transformation_id: {transformation_id}, field_path: {field_path}, hashed_field_value: [REDACTED]"
            )
        })
    }

    pub async fn update_by_primary_staging_entry_id(
        conn: &impl WriteConnection,
        primary_staging_entry_id: &str,
        search_duplicate_update: SearchDuplicateUpdateInternal,
    ) -> StorageResult<Self> {
        generics::generic_update_with_unique_predicate_get_result::<search_duplicate::table, _, _, _>(
            conn,
            dsl::primary_staging_entry_id.eq(primary_staging_entry_id.to_owned()),
            search_duplicate_update,
        )
        .await
        .attach_with(|| format!("Error while updating search duplicates for primary_staging_entry_id: {primary_staging_entry_id}"))
    }

    /// Sets the status of the search duplicate of every given staging entry. Fails if any of
    /// them has none.
    pub async fn update_status_by_primary_staging_entry_ids(
        conn: &impl WriteConnection,
        primary_staging_entry_ids: impl IntoIterator<Item = String>,
        status: SearchDuplicateStatus,
    ) -> StorageResult<()> {
        let unique_ids: BTreeSet<String> = primary_staging_entry_ids.into_iter().collect();

        for ids in chunked(unique_ids, SEARCH_DUPLICATE_UPDATE_CHUNK_SIZE) {
            let expected_count = ids.len();
            let update: SearchDuplicateUpdateInternal =
                SearchDuplicateUpdate::StatusUpdate { status }.into();
            let query = diesel::update(
                dsl::search_duplicate.filter(dsl::primary_staging_entry_id.eq_any(ids)),
            )
            .set(update);

            let updated_count =
                generics::db_metrics::track_database_call::<search_duplicate::table, _, _>(
                    query.execute_async(conn.inner()),
                    generics::db_metrics::DatabaseOperation::Update,
                )
                .await
                .map_err(|error| Report::new(errors::DatabaseError::from(error)))
                .attach_with(|| {
                    format!("Error while setting {expected_count} search duplicates to {status}")
                })?;

            if updated_count != expected_count {
                return Err(Report::new(errors::DatabaseError::NotFound).attach(format!(
                    "Set {updated_count} of {expected_count} search duplicates to {status}"
                )));
            }
        }

        Ok(())
    }
}

impl SearchDuplicateNew {
    pub async fn insert(self, conn: &impl WriteConnection) -> StorageResult<SearchDuplicate> {
        generics::generic_insert(conn, self).await
    }

    pub async fn batch_insert(
        conn: &impl WriteConnection,
        search_duplicates: Vec<Self>,
    ) -> StorageResult<Vec<SearchDuplicate>> {
        let duplicate_count = search_duplicates.len();
        let query = diesel::insert_into(search_duplicate::table).values(search_duplicates);

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<search_duplicate::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Insert,
        )
        .await
        .change_context(errors::DatabaseError::Others)
        .attach_with(|| format!("Error while batch inserting {duplicate_count} search duplicates"))
    }
}
