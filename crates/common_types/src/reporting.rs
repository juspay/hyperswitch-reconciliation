use std::path::PathBuf;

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
    Immediate(DefinedTimeRange),
}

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
    Generated {
        window: DefinedTimeRange,
        file_key: PathBuf,
    },
    GenerationFailed {
        window: DefinedTimeRange,
        error_message: String,
    },
    Delivery {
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
                | ReportScheduleHistoryDataV1::Generated { window, .. }
                | ReportScheduleHistoryDataV1::GenerationFailed { window, .. }
                | ReportScheduleHistoryDataV1::Delivery { window, .. }
                | ReportScheduleHistoryDataV1::DeliveryFailed { window, .. },
            ) => window,
        }
    }
}

common_utils::impl_to_sql_from_sql_json!(ReportScheduleHistoryData);
