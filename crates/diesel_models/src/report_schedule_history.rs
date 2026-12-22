use std::path::PathBuf;

use common_enums::ReportRunStatus;
use common_types::{
    date_time::DefinedTimeRange,
    reporting::{ReportScheduleHistoryData, ReportScheduleHistoryDataV1},
};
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
    pub data: ReportScheduleHistoryData,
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
    pub data: ReportScheduleHistoryData,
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
        window: DefinedTimeRange,
    ) -> Self {
        let now = date_time::now();

        Self {
            id: generate_id_with_default_len("rpt_hist"),
            report_schedule_history_id,
            report_schedule_id,
            profile_id,
            status: ReportRunStatus::GenerationPending,
            scheduler_execution_id,
            data: ReportScheduleHistoryData::V1(ReportScheduleHistoryDataV1::Pending { window }),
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
        let window = *previous.data.window();

        let (status, data) = match update {
            ReportScheduleHistoryVersionUpdate::GenerationProcessingUpdate => (
                ReportRunStatus::GenerationProcessing,
                ReportScheduleHistoryDataV1::Pending { window },
            ),
            ReportScheduleHistoryVersionUpdate::GenerationProcessedUpdate { file_key } => (
                ReportRunStatus::GenerationProcessed,
                ReportScheduleHistoryDataV1::Generated { window, file_key },
            ),
            ReportScheduleHistoryVersionUpdate::GenerationFailedUpdate { error_message } => (
                ReportRunStatus::GenerationFailed,
                ReportScheduleHistoryDataV1::GenerationFailed {
                    window,
                    error_message,
                },
            ),
            ReportScheduleHistoryVersionUpdate::DeliveryPendingUpdate {
                file_key,
                deliver_job_id,
            } => (
                ReportRunStatus::DeliveryPending,
                ReportScheduleHistoryDataV1::Delivery {
                    window,
                    file_key,
                    deliver_job_id,
                },
            ),
            ReportScheduleHistoryVersionUpdate::DeliveryProcessingUpdate {
                file_key,
                deliver_job_id,
            } => (
                ReportRunStatus::DeliveryProcessing,
                ReportScheduleHistoryDataV1::Delivery {
                    window,
                    file_key,
                    deliver_job_id,
                },
            ),
            ReportScheduleHistoryVersionUpdate::DeliveryProcessedUpdate {
                file_key,
                deliver_job_id,
            } => (
                ReportRunStatus::DeliveryProcessed,
                ReportScheduleHistoryDataV1::Delivery {
                    window,
                    file_key,
                    deliver_job_id,
                },
            ),
            ReportScheduleHistoryVersionUpdate::DeliveryFailedUpdate {
                file_key,
                deliver_job_id,
                error_message,
            } => (
                ReportRunStatus::DeliveryFailed,
                ReportScheduleHistoryDataV1::DeliveryFailed {
                    window,
                    file_key,
                    deliver_job_id,
                    error_message,
                },
            ),
        };

        Self {
            id: generate_id_with_default_len("rpt_hist"),
            report_schedule_history_id: previous.report_schedule_history_id,
            report_schedule_id: previous.report_schedule_id,
            profile_id: previous.profile_id,
            status,
            scheduler_execution_id: previous.scheduler_execution_id,
            data: ReportScheduleHistoryData::V1(data),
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
    GenerationProcessedUpdate {
        file_key: PathBuf,
    },
    GenerationFailedUpdate {
        error_message: String,
    },
    DeliveryPendingUpdate {
        file_key: PathBuf,
        deliver_job_id: String,
    },
    DeliveryProcessingUpdate {
        file_key: PathBuf,
        deliver_job_id: String,
    },
    DeliveryProcessedUpdate {
        file_key: PathBuf,
        deliver_job_id: String,
    },
    DeliveryFailedUpdate {
        file_key: PathBuf,
        deliver_job_id: String,
        error_message: String,
    },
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
