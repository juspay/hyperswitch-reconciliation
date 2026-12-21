use common_enums::ReportRunStatus;
use common_types::reporting::ReportRunData;
use common_utils::{date_time, id_generation::generate_id_with_default_len};
use diesel::{AsChangeset, Insertable, Queryable};
use time::PrimitiveDateTime;

use crate::schema::report_schedule_history;

#[derive(Clone, Debug, Queryable)]
#[diesel(table_name = report_schedule_history)]
pub struct ReportScheduleHistory {
    pub id: String,
    pub report_schedule_history_id: String,
    pub report_schedule_id: String,
    pub profile_id: String,
    pub status: ReportRunStatus,
    pub scheduler_execution_id: String,
    pub generate_job_id: Option<String>,
    pub deliver_job_id: Option<String>,
    pub window_start: PrimitiveDateTime,
    pub window_end: PrimitiveDateTime,
    pub data: Option<ReportRunData>,
    pub version: i32,
    pub discarded_at: Option<PrimitiveDateTime>,
    pub discarded_status: Option<ReportRunStatus>,
    pub created_at: PrimitiveDateTime,
    pub last_modified_at: PrimitiveDateTime,
}

#[derive(Clone, Debug, Insertable)]
#[diesel(table_name = report_schedule_history)]
pub struct ReportScheduleHistoryNew {
    pub id: String,
    pub report_schedule_history_id: String,
    pub report_schedule_id: String,
    pub profile_id: String,
    pub status: ReportRunStatus,
    pub scheduler_execution_id: String,
    pub generate_job_id: Option<String>,
    pub deliver_job_id: Option<String>,
    pub window_start: PrimitiveDateTime,
    pub window_end: PrimitiveDateTime,
    pub data: Option<ReportRunData>,
    pub version: i32,
    pub discarded_at: Option<PrimitiveDateTime>,
    pub discarded_status: Option<ReportRunStatus>,
    pub created_at: PrimitiveDateTime,
    pub last_modified_at: PrimitiveDateTime,
}

impl ReportScheduleHistoryNew {
    pub fn new(
        report_schedule_history_id: String,
        report_schedule_id: String,
        profile_id: String,
        scheduler_execution_id: String,
        generate_job_id: String,
        window_start: PrimitiveDateTime,
        window_end: PrimitiveDateTime,
    ) -> Self {
        let now = date_time::now();
        Self {
            id: generate_id_with_default_len("rpt_hist"),
            report_schedule_history_id,
            report_schedule_id,
            profile_id,
            status: ReportRunStatus::GenerationPending,
            scheduler_execution_id,
            generate_job_id: Some(generate_job_id),
            deliver_job_id: None,
            window_start,
            window_end,
            data: None,
            version: 1,
            discarded_at: None,
            discarded_status: None,
            created_at: now,
            last_modified_at: now,
        }
    }

    pub fn new_versioned(
        previous: ReportScheduleHistory,
        update: ReportScheduleHistoryVersionUpdate,
    ) -> Self {
        let now = date_time::now();
        let mut deliver_job_id = previous.deliver_job_id;
        let mut data = previous.data;

        let status = match update {
            ReportScheduleHistoryVersionUpdate::GenerationProcessingUpdate => {
                ReportRunStatus::GenerationProcessing
            }
            ReportScheduleHistoryVersionUpdate::GenerationProcessedUpdate { data: new_data } => {
                data = Some(new_data);
                ReportRunStatus::GenerationProcessed
            }
            ReportScheduleHistoryVersionUpdate::GenerationFailedUpdate { data: new_data } => {
                data = Some(new_data);
                ReportRunStatus::GenerationFailed
            }
            ReportScheduleHistoryVersionUpdate::DeliveryPendingUpdate {
                deliver_job_id: job_id,
            } => {
                deliver_job_id = Some(job_id);
                ReportRunStatus::DeliveryPending
            }
            ReportScheduleHistoryVersionUpdate::DeliveryProcessingUpdate => {
                ReportRunStatus::DeliveryProcessing
            }
            ReportScheduleHistoryVersionUpdate::DeliveryProcessedUpdate { data: new_data } => {
                data = Some(new_data);
                ReportRunStatus::DeliveryProcessed
            }
            ReportScheduleHistoryVersionUpdate::DeliveryFailedUpdate { data: new_data } => {
                data = Some(new_data);
                ReportRunStatus::DeliveryFailed
            }
        };

        Self {
            id: generate_id_with_default_len("rpt_hist"),
            report_schedule_history_id: previous.report_schedule_history_id,
            report_schedule_id: previous.report_schedule_id,
            profile_id: previous.profile_id,
            status,
            scheduler_execution_id: previous.scheduler_execution_id,
            generate_job_id: previous.generate_job_id,
            deliver_job_id,
            window_start: previous.window_start,
            window_end: previous.window_end,
            data,
            version: previous.version + 1,
            discarded_at: None,
            discarded_status: None,
            created_at: now,
            last_modified_at: now,
        }
    }
}

#[derive(Debug, Clone)]
pub enum ReportScheduleHistoryVersionUpdate {
    GenerationProcessingUpdate,
    GenerationProcessedUpdate { data: ReportRunData },
    GenerationFailedUpdate { data: ReportRunData },
    DeliveryPendingUpdate { deliver_job_id: String },
    DeliveryProcessingUpdate,
    DeliveryProcessedUpdate { data: ReportRunData },
    DeliveryFailedUpdate { data: ReportRunData },
}

#[derive(Debug, Clone)]
pub enum ReportScheduleHistoryUpdate {
    DiscardUpdate { original_status: ReportRunStatus },
}

#[derive(Clone, Debug, AsChangeset)]
#[diesel(table_name = report_schedule_history)]
pub struct ReportScheduleHistoryUpdateInternal {
    pub status: ReportRunStatus,
    pub discarded_at: PrimitiveDateTime,
    pub discarded_status: ReportRunStatus,
    pub last_modified_at: PrimitiveDateTime,
}

impl From<ReportScheduleHistoryUpdate> for ReportScheduleHistoryUpdateInternal {
    fn from(update: ReportScheduleHistoryUpdate) -> Self {
        let now = date_time::now();
        match update {
            ReportScheduleHistoryUpdate::DiscardUpdate { original_status } => Self {
                status: ReportRunStatus::Discarded,
                discarded_at: now,
                discarded_status: original_status,
                last_modified_at: now,
            },
        }
    }
}
