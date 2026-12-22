use async_trait::async_trait;
use diesel_models::{
    report_schedule::{ReportSchedule, ReportScheduleNew},
    StorageResult,
};

use crate::Store;

#[async_trait]
pub trait ReportScheduleReadInterface {
    async fn find_report_schedule_by_id(&self, id: &str) -> StorageResult<ReportSchedule>;

    async fn find_report_schedule_by_profile_id_and_report_schedule_id(
        &self,
        profile_id: &str,
        report_schedule_id: &str,
    ) -> StorageResult<ReportSchedule>;

    async fn list_report_schedules_by_profile_id(
        &self,
        profile_id: &str,
    ) -> StorageResult<Vec<ReportSchedule>>;
}

#[async_trait]
pub trait ReportScheduleWriteInterface {
    async fn insert_report_schedule(
        &self,
        report_schedule: ReportScheduleNew,
    ) -> StorageResult<ReportSchedule>;
}

#[async_trait]
impl ReportScheduleReadInterface for Store {
    async fn find_report_schedule_by_id(&self, id: &str) -> StorageResult<ReportSchedule> {
        let conn = self.read_conn().await?;
        ReportSchedule::find_by_id(&conn, id).await
    }

    async fn find_report_schedule_by_profile_id_and_report_schedule_id(
        &self,
        profile_id: &str,
        report_schedule_id: &str,
    ) -> StorageResult<ReportSchedule> {
        let conn = self.read_conn().await?;
        ReportSchedule::find_by_profile_id_and_id(&conn, profile_id, report_schedule_id).await
    }

    async fn list_report_schedules_by_profile_id(
        &self,
        profile_id: &str,
    ) -> StorageResult<Vec<ReportSchedule>> {
        let conn = self.read_conn().await?;
        ReportSchedule::list_by_profile_id(&conn, profile_id).await
    }
}

#[async_trait]
impl ReportScheduleWriteInterface for Store {
    async fn insert_report_schedule(
        &self,
        report_schedule: ReportScheduleNew,
    ) -> StorageResult<ReportSchedule> {
        let conn = self.write_conn().await?;
        report_schedule.insert(&conn).await
    }
}
