use async_trait::async_trait;
use diesel_models::{
    report_schedule_history::{ReportScheduleHistory, ReportScheduleHistoryNew},
    StorageResult,
};

use crate::Store;

#[async_trait]
pub trait ReportScheduleHistoryReadInterface {
    async fn list_report_schedule_history_by_report_schedule_id_and_profile_id(
        &self,
        report_schedule_id: &str,
        profile_id: &str,
    ) -> StorageResult<Vec<ReportScheduleHistory>>;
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
    async fn list_report_schedule_history_by_report_schedule_id_and_profile_id(
        &self,
        report_schedule_id: &str,
        profile_id: &str,
    ) -> StorageResult<Vec<ReportScheduleHistory>> {
        let conn = self.read_conn().await?;
        ReportScheduleHistory::list_by_report_schedule_id_and_profile_id(
            &conn,
            report_schedule_id,
            profile_id,
        )
        .await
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
