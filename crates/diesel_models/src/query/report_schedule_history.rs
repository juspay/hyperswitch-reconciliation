use async_bb8_diesel::AsyncRunQueryDsl;
use diesel::{debug_query, pg::Pg, prelude::*};
use error_stack::ResultExt;
use recon_env::logging;

use crate::{
    connection::{ReadConnection, WriteConnection},
    errors::DatabaseError,
    query::generics,
    report_schedule_history::{ReportScheduleHistory, ReportScheduleHistoryNew},
    schema::report_schedule_history::{self, dsl},
    StorageResult,
};

impl ReportScheduleHistoryNew {
    pub async fn insert(self, conn: &impl WriteConnection) -> StorageResult<ReportScheduleHistory> {
        generics::generic_insert(conn, self).await
    }
}

impl ReportScheduleHistory {
    /// Finds the latest version of a run. Older versions have `discarded_at` set.
    pub async fn find_latest_version_by_report_schedule_history_id(
        conn: &impl ReadConnection,
        report_schedule_history_id: &str,
    ) -> StorageResult<Self> {
        let predicate = dsl::report_schedule_history_id
            .eq(report_schedule_history_id.to_owned())
            .and(dsl::discarded_at.is_null());

        generics::generic_find_one::<report_schedule_history::table, _, _>(conn, predicate).await
    }

    pub async fn find_latest_version_by_report_schedule_history_id_and_profile_id(
        conn: &impl ReadConnection,
        report_schedule_history_id: &str,
        profile_id: &str,
    ) -> StorageResult<Self> {
        let predicate = dsl::report_schedule_history_id
            .eq(report_schedule_history_id.to_owned())
            .and(dsl::profile_id.eq(profile_id.to_owned()))
            .and(dsl::discarded_at.is_null());

        generics::generic_find_one::<report_schedule_history::table, _, _>(conn, predicate).await
    }

    /// Lists the latest version of every run of a schedule, newest first.
    pub async fn list_by_profile_id_and_report_schedule_id(
        conn: &impl ReadConnection,
        profile_id: &str,
        report_schedule_id: &str,
    ) -> StorageResult<Vec<Self>> {
        let query = dsl::report_schedule_history
            .filter(dsl::profile_id.eq(profile_id.to_owned()))
            .filter(dsl::report_schedule_id.eq(report_schedule_id.to_owned()))
            .filter(dsl::discarded_at.is_null())
            .order((dsl::created_at.desc(), dsl::id.desc()));

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<report_schedule_history::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!("Error while listing report runs for report_schedule_id: {report_schedule_id}")
        })
    }
}
