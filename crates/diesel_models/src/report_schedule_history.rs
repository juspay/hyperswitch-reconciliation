use std::path::PathBuf;

use common_enums::ReportHistoryStatus;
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
    pub status: ReportHistoryStatus,
    pub scheduler_execution_id: String,
    pub data: ReportScheduleHistoryData,
    pub version: i32,
    pub discarded_at: Option<PrimitiveDateTime>,
    pub discarded_status: Option<ReportHistoryStatus>,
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
    pub status: ReportHistoryStatus,
    pub scheduler_execution_id: String,
    pub data: ReportScheduleHistoryData,
    pub version: i32,
    pub discarded_at: Option<PrimitiveDateTime>,
    pub discarded_status: Option<ReportHistoryStatus>,
    pub created_at: PrimitiveDateTime,
    pub last_modified_at: PrimitiveDateTime,
}

impl ReportScheduleHistoryNew {
    pub fn new(
        report_schedule_id: String,
        profile_id: String,
        scheduler_execution_id: String,
        window: DefinedTimeRange,
    ) -> Self {
        let now = date_time::now();
        let data = ReportScheduleHistoryData::V1(ReportScheduleHistoryDataV1::Pending { window });

        Self {
            id: generate_id_with_default_len("rpt_hist"),
            report_schedule_history_id: generate_id_with_default_len("rpt_hist_main"),
            report_schedule_id,
            profile_id,
            status: (&data).into(),
            scheduler_execution_id,
            data,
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

        let data = ReportScheduleHistoryData::V1(match update {
            ReportScheduleHistoryVersionUpdate::GenerationPendingUpdate { generate_job_id } => {
                ReportScheduleHistoryDataV1::GenerationPending {
                    window,
                    generate_job_id,
                }
            }
            ReportScheduleHistoryVersionUpdate::GenerationProcessingUpdate { generate_job_id } => {
                ReportScheduleHistoryDataV1::GenerationProcessing {
                    window,
                    generate_job_id,
                }
            }
            ReportScheduleHistoryVersionUpdate::GenerationProcessedUpdate {
                generate_job_id,
                file_key,
            } => ReportScheduleHistoryDataV1::GenerationProcessed {
                window,
                generate_job_id,
                file_key,
            },
            ReportScheduleHistoryVersionUpdate::GenerationFailedUpdate {
                generate_job_id,
                error_message,
            } => ReportScheduleHistoryDataV1::GenerationFailed {
                window,
                generate_job_id,
                error_message,
            },
            ReportScheduleHistoryVersionUpdate::DeliveryPendingUpdate {
                file_key,
                deliver_job_id,
            } => ReportScheduleHistoryDataV1::DeliveryPending {
                window,
                file_key,
                deliver_job_id,
            },
            ReportScheduleHistoryVersionUpdate::DeliveryProcessingUpdate {
                file_key,
                deliver_job_id,
            } => ReportScheduleHistoryDataV1::DeliveryProcessing {
                window,
                file_key,
                deliver_job_id,
            },
            ReportScheduleHistoryVersionUpdate::DeliveryProcessedUpdate {
                file_key,
                deliver_job_id,
            } => ReportScheduleHistoryDataV1::DeliveryProcessed {
                window,
                file_key,
                deliver_job_id,
            },
            ReportScheduleHistoryVersionUpdate::DeliveryFailedUpdate {
                file_key,
                deliver_job_id,
                error_message,
            } => ReportScheduleHistoryDataV1::DeliveryFailed {
                window,
                file_key,
                deliver_job_id,
                error_message,
            },
        });

        Self {
            id: generate_id_with_default_len("rpt_hist"),
            report_schedule_history_id: previous.report_schedule_history_id,
            report_schedule_id: previous.report_schedule_id,
            profile_id: previous.profile_id,
            status: (&data).into(),
            scheduler_execution_id: previous.scheduler_execution_id,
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
    GenerationPendingUpdate {
        generate_job_id: String,
    },
    GenerationProcessingUpdate {
        generate_job_id: String,
    },
    GenerationProcessedUpdate {
        generate_job_id: String,
        file_key: PathBuf,
    },
    GenerationFailedUpdate {
        generate_job_id: String,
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
    DiscardUpdate {
        original_status: ReportHistoryStatus,
    },
}

#[derive(Clone, Debug, AsChangeset)]
#[diesel(table_name = report_schedule_history)]
pub struct ReportScheduleHistoryUpdateInternal {
    pub status: ReportHistoryStatus,
    pub discarded_at: PrimitiveDateTime,
    pub discarded_status: ReportHistoryStatus,
    pub last_modified_at: PrimitiveDateTime,
}

impl From<ReportScheduleHistoryUpdate> for ReportScheduleHistoryUpdateInternal {
    fn from(update: ReportScheduleHistoryUpdate) -> Self {
        let now = date_time::now();

        match update {
            ReportScheduleHistoryUpdate::DiscardUpdate { original_status } => Self {
                status: ReportHistoryStatus::Discarded,
                discarded_at: now,
                discarded_status: original_status,
                last_modified_at: now,
            },
        }
    }
}
