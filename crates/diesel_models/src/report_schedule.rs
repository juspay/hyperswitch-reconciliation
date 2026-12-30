use common_enums::ReportScheduleStatus;
use common_types::reporting::ReportScheduleData;
use common_utils::{date_time, id_generation::generate_id_with_default_len, id_type::MerchantId};
use diesel::{AsChangeset, Insertable, Queryable};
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

#[derive(Debug, Clone)]
pub enum ReportScheduleUpdate {
    StatusUpdate { schedule_data: ReportScheduleData },
}

#[derive(Debug, AsChangeset)]
#[diesel(table_name = report_schedule)]
pub struct ReportScheduleUpdateInternal {
    pub status: ReportScheduleStatus,
    pub schedule_data: ReportScheduleData,
    pub last_modified_at: PrimitiveDateTime,
}

impl From<ReportScheduleUpdate> for ReportScheduleUpdateInternal {
    fn from(update: ReportScheduleUpdate) -> Self {
        let last_modified_at = date_time::now();

        match update {
            ReportScheduleUpdate::StatusUpdate { schedule_data } => Self {
                status: (&schedule_data).into(),
                schedule_data,
                last_modified_at,
            },
        }
    }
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
