use common_enums::ReportScheduleStatus;
use common_types::reporting::{ReportTrigger, ReportType};
use common_utils::{
    date_time, encryption::Encryption, id_generation::generate_id_with_default_len,
    id_type::MerchantId,
};
use diesel::{
    deserialize::FromSqlRow, expression::AsExpression, sql_types::Jsonb, Insertable, Queryable,
};
use serde::{Deserialize, Serialize};
use time::PrimitiveDateTime;

use crate::schema::report_schedule;

#[derive(Clone, Debug, Queryable)]
#[diesel(table_name = report_schedule)]
pub struct ReportSchedule {
    pub id: String,
    pub merchant_id: MerchantId,
    pub profile_id: String,
    pub config_id: String,
    pub status: ReportScheduleStatus,
    pub schedule_data: ReportScheduleData,
    pub is_active: bool,
    pub created_at: PrimitiveDateTime,
    pub last_modified_at: PrimitiveDateTime,
}

#[derive(Clone, Debug, Insertable)]
#[diesel(table_name = report_schedule)]
pub struct ReportScheduleNew {
    pub id: String,
    pub merchant_id: MerchantId,
    pub profile_id: String,
    pub config_id: String,
    pub status: ReportScheduleStatus,
    pub schedule_data: ReportScheduleData,
    pub is_active: bool,
    pub created_at: PrimitiveDateTime,
    pub last_modified_at: PrimitiveDateTime,
}

impl ReportScheduleNew {
    pub fn new(
        merchant_id: MerchantId,
        profile_id: String,
        config_id: String,
        schedule_data: ReportScheduleData,
    ) -> Self {
        let now = date_time::now();

        Self {
            id: generate_id_with_default_len("rpt_sched"),
            merchant_id,
            profile_id,
            config_id,
            status: (&schedule_data).into(),
            schedule_data,
            is_active: true,
            created_at: now,
            last_modified_at: now,
        }
    }
}

/// Lives here, not in `common_types`, because it contains `Encryption`.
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
