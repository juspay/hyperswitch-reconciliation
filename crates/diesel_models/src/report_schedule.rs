use common_types::reporting::{ReportTrigger, ReportType};
use common_utils::{date_time, encryption::Encryption, id_type::MerchantId};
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
    pub scheduler_job_id: String,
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
    pub scheduler_job_id: String,
    pub schedule_data: ReportScheduleData,
    pub is_active: bool,
    pub created_at: PrimitiveDateTime,
    pub last_modified_at: PrimitiveDateTime,
}

impl ReportScheduleNew {
    /// `id` is passed in because the scheduler job is created with it before the row exists.
    pub fn new(
        id: String,
        merchant_id: MerchantId,
        profile_id: String,
        config_id: String,
        scheduler_job_id: String,
        schedule_data: ReportScheduleData,
    ) -> Self {
        let now = date_time::now();

        Self {
            id,
            merchant_id,
            profile_id,
            config_id,
            scheduler_job_id,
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
pub struct ReportScheduleDataV1 {
    pub report_type: ReportType,
    pub delivery: ReportDelivery,
    pub trigger: ReportTrigger,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "delivery_type", rename_all = "snake_case")]
pub enum ReportDelivery {
    Email { emails: Vec<Encryption> },
    Webhook { url: String },
}

common_utils::impl_to_sql_from_sql_json!(ReportScheduleData);
