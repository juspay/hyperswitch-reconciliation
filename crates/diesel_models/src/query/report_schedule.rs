use async_bb8_diesel::AsyncRunQueryDsl;
use diesel::{debug_query, pg::Pg, prelude::*};
use error_stack::ResultExt;
use recon_env::logging;

use crate::{
    connection::{ReadConnection, WriteConnection},
    errors::DatabaseError,
    query::generics,
    report_schedule::{ReportSchedule, ReportScheduleNew},
    schema::report_schedule::{self, dsl},
    StorageResult,
};

impl ReportScheduleNew {
    pub async fn insert(self, conn: &impl WriteConnection) -> StorageResult<ReportSchedule> {
        generics::generic_insert(conn, self).await
    }
}

impl ReportSchedule {
    pub async fn find_by_id(conn: &impl ReadConnection, id: &str) -> StorageResult<Self> {
        generics::generic_find_by_id::<report_schedule::table, _, _>(conn, id.to_owned()).await
    }

    pub async fn find_by_profile_id_and_id(
        conn: &impl ReadConnection,
        profile_id: &str,
        id: &str,
    ) -> StorageResult<Self> {
        let predicate = dsl::profile_id
            .eq(profile_id.to_owned())
            .and(dsl::id.eq(id.to_owned()));

        generics::generic_find_one::<report_schedule::table, _, _>(conn, predicate).await
    }

    pub async fn list_by_profile_id(
        conn: &impl ReadConnection,
        profile_id: &str,
    ) -> StorageResult<Vec<Self>> {
        let query = dsl::report_schedule
            .filter(dsl::profile_id.eq(profile_id.to_owned()))
            .order((dsl::created_at.desc(), dsl::id.desc()));

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<report_schedule::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!("Error while listing report schedules for profile_id: {profile_id}")
        })
    }
}
