use diesel::prelude::*;

use crate::{
    connection::{ReadConnection, WriteConnection},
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
    pub async fn find_by_id_and_profile_id(
        conn: &impl ReadConnection,
        id: &str,
        profile_id: &str,
    ) -> StorageResult<Self> {
        generics::generic_find_one::<report_schedule_history::table, _, _>(
            conn,
            dsl::id
                .eq(id.to_owned())
                .and(dsl::profile_id.eq(profile_id.to_owned())),
        )
        .await
    }
}
