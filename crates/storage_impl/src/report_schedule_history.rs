use async_trait::async_trait;
use diesel_models::{
    report_schedule_history::{ReportScheduleHistory, ReportScheduleHistoryNew},
    StorageResult,
};

use crate::Store;

#[async_trait]
pub trait ReportScheduleHistoryReadInterface {
    async fn find_report_schedule_history_by_id_and_profile_id(
        &self,
        id: &str,
        profile_id: &str,
    ) -> StorageResult<ReportScheduleHistory>;
}

#[async_trait]
pub trait ReportScheduleHistoryWriteInterface {
    async fn insert_report_schedule_history(
        &self,
        report_schedule_history: ReportScheduleHistoryNew,
    ) -> StorageResult<ReportScheduleHistory>;
}

#[async_trait]
impl ReportScheduleHistoryReadInterface for Store {
    async fn find_report_schedule_history_by_id_and_profile_id(
        &self,
        id: &str,
        profile_id: &str,
    ) -> StorageResult<ReportScheduleHistory> {
        let conn = self.read_conn().await?;
        ReportScheduleHistory::find_by_id_and_profile_id(&conn, id, profile_id).await
    }
}

#[async_trait]
impl ReportScheduleHistoryWriteInterface for Store {
    async fn insert_report_schedule_history(
        &self,
        report_schedule_history: ReportScheduleHistoryNew,
    ) -> StorageResult<ReportScheduleHistory> {
        let conn = self.write_conn().await?;
        report_schedule_history.insert(&conn).await
    }
}
