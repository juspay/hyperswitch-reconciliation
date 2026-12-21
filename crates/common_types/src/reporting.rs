use std::path::PathBuf;

use common_utils::custom_serde::iso8601;
use diesel::{deserialize::FromSqlRow, expression::AsExpression, sql_types::Jsonb};
use serde::{Deserialize, Serialize};
use time::PrimitiveDateTime;
use utoipa::ToSchema;

use crate::date_time::DefinedTimeRange;

#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
#[serde(tag = "report_type", rename_all = "snake_case")]
pub enum ReportParams {
    Transaction { rule_id: String },
    Exception { rule_id: String },
    TransactionFlow { flow_config_id: String },
}

#[derive(Clone, Debug, Deserialize, Serialize, AsExpression, FromSqlRow)]
#[diesel(sql_type = Jsonb)]
#[serde(tag = "data_version", rename_all = "snake_case")]
pub enum ReportScheduleData {
    V1(ReportScheduleDataV1),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ReportScheduleDataV1 {
    pub report_params: ReportParams,
    pub webhook_url: String,
    pub trigger: ReportTrigger,
}

/// When the schedule runs and which window it reports on.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "trigger_type", rename_all = "snake_case")]
pub enum ReportTrigger {
    /// Runs once, now, for a fixed window.
    Immediate(DefinedTimeRange),
}

common_utils::impl_to_sql_from_sql_json!(ReportScheduleData);

#[derive(Clone, Debug, Deserialize, Serialize, AsExpression, FromSqlRow)]
#[diesel(sql_type = Jsonb)]
#[serde(tag = "data_version", rename_all = "snake_case")]
pub enum ReportRunData {
    V1(ReportRunDataV1),
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct ReportRunDataV1 {
    /// Set by generate once the file is uploaded.
    pub report_file_key: Option<PathBuf>,
    pub row_count: Option<u64>,
    /// Set when a step fails.
    pub error_message: Option<String>,
    /// The scheduler attempt that wrote this version.
    pub attempt: Option<u32>,
    /// Set by deliver when the webhook gets a 2xx.
    #[serde(default, with = "iso8601::option")]
    pub delivered_at: Option<PrimitiveDateTime>,
}

common_utils::impl_to_sql_from_sql_json!(ReportRunData);
