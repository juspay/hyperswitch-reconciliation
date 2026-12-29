use std::path::PathBuf;

use common_enums::{ReportHistoryStatus, ReportScheduleStatus};
use common_utils::encryption::Encryption;
use diesel::{deserialize::FromSqlRow, expression::AsExpression, sql_types::Jsonb};
use serde::{Deserialize, Serialize};

use crate::date_time::DefinedTimeRange;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "report_type", rename_all = "snake_case")]
pub enum ReportType {
    Transaction { rule_id: String },
    Exception { rule_id: String },
    TransactionFlow { flow_config_id: String },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "trigger_type", rename_all = "snake_case")]
pub enum ReportTrigger {
    Immediate { window: DefinedTimeRange },
}

#[derive(Clone, Debug, Deserialize, Serialize, AsExpression, FromSqlRow)]
#[diesel(sql_type = Jsonb)]
#[serde(tag = "data_version", rename_all = "snake_case")]
pub enum ReportScheduleData {
    V1(ReportScheduleDataV1),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ReportScheduleDataV1 {
    Pending {
        report_type: ReportType,
        delivery: ReportDelivery,
        trigger: ReportTrigger,
    },
    Processed {
        report_type: ReportType,
        delivery: ReportDelivery,
        trigger: ReportTrigger,
        scheduler_job_id: String,
    },
    Failed {
        report_type: ReportType,
        delivery: ReportDelivery,
        trigger: ReportTrigger,
        error_message: String,
    },
}

impl From<&ReportScheduleData> for ReportScheduleStatus {
    fn from(data: &ReportScheduleData) -> Self {
        match data {
            ReportScheduleData::V1(v1_data) => v1_data.into(),
        }
    }
}

impl From<&ReportScheduleDataV1> for ReportScheduleStatus {
    fn from(data: &ReportScheduleDataV1) -> Self {
        match data {
            ReportScheduleDataV1::Pending { .. } => Self::Pending,
            ReportScheduleDataV1::Processed { .. } => Self::Processed,
            ReportScheduleDataV1::Failed { .. } => Self::Failed,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "delivery_type", rename_all = "snake_case")]
pub enum ReportDelivery {
    Email { emails: Vec<Encryption> },
    Webhook { url: String },
}

common_utils::impl_to_sql_from_sql_json!(ReportScheduleData);

#[derive(Clone, Debug, Deserialize, Serialize, AsExpression, FromSqlRow)]
#[diesel(sql_type = Jsonb)]
#[serde(tag = "data_version", rename_all = "snake_case")]
pub enum ReportScheduleHistoryData {
    V1(ReportScheduleHistoryDataV1),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum ReportScheduleHistoryDataV1 {
    Pending {
        window: DefinedTimeRange,
    },
    GenerationPending {
        window: DefinedTimeRange,
        generate_job_id: String,
    },
    GenerationProcessing {
        window: DefinedTimeRange,
        generate_job_id: String,
    },
    GenerationProcessed {
        window: DefinedTimeRange,
        generate_job_id: String,
        file_key: PathBuf,
    },
    GenerationFailed {
        window: DefinedTimeRange,
        generate_job_id: String,
        error_message: String,
    },
    DeliveryPending {
        window: DefinedTimeRange,
        file_key: PathBuf,
        deliver_job_id: String,
    },
    DeliveryProcessing {
        window: DefinedTimeRange,
        file_key: PathBuf,
        deliver_job_id: String,
    },
    DeliveryProcessed {
        window: DefinedTimeRange,
        file_key: PathBuf,
        deliver_job_id: String,
    },
    DeliveryFailed {
        window: DefinedTimeRange,
        file_key: PathBuf,
        deliver_job_id: String,
        error_message: String,
    },
}

impl ReportScheduleHistoryData {
    pub fn window(&self) -> &DefinedTimeRange {
        match self {
            Self::V1(
                ReportScheduleHistoryDataV1::Pending { window }
                | ReportScheduleHistoryDataV1::GenerationPending { window, .. }
                | ReportScheduleHistoryDataV1::GenerationProcessing { window, .. }
                | ReportScheduleHistoryDataV1::GenerationProcessed { window, .. }
                | ReportScheduleHistoryDataV1::GenerationFailed { window, .. }
                | ReportScheduleHistoryDataV1::DeliveryPending { window, .. }
                | ReportScheduleHistoryDataV1::DeliveryProcessing { window, .. }
                | ReportScheduleHistoryDataV1::DeliveryProcessed { window, .. }
                | ReportScheduleHistoryDataV1::DeliveryFailed { window, .. },
            ) => window,
        }
    }
}

impl From<&ReportScheduleHistoryData> for ReportHistoryStatus {
    fn from(data: &ReportScheduleHistoryData) -> Self {
        match data {
            ReportScheduleHistoryData::V1(v1_data) => v1_data.into(),
        }
    }
}

impl From<&ReportScheduleHistoryDataV1> for ReportHistoryStatus {
    fn from(data: &ReportScheduleHistoryDataV1) -> Self {
        match data {
            ReportScheduleHistoryDataV1::Pending { .. } => Self::Pending,
            ReportScheduleHistoryDataV1::GenerationPending { .. } => Self::GenerationPending,
            ReportScheduleHistoryDataV1::GenerationProcessing { .. } => Self::GenerationProcessing,
            ReportScheduleHistoryDataV1::GenerationProcessed { .. } => Self::GenerationProcessed,
            ReportScheduleHistoryDataV1::GenerationFailed { .. } => Self::GenerationFailed,
            ReportScheduleHistoryDataV1::DeliveryPending { .. } => Self::DeliveryPending,
            ReportScheduleHistoryDataV1::DeliveryProcessing { .. } => Self::DeliveryProcessing,
            ReportScheduleHistoryDataV1::DeliveryProcessed { .. } => Self::DeliveryProcessed,
            ReportScheduleHistoryDataV1::DeliveryFailed { .. } => Self::DeliveryFailed,
        }
    }
}

common_utils::impl_to_sql_from_sql_json!(ReportScheduleHistoryData);
