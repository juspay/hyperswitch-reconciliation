use common_types::reporting::ReportScheduleData;
use common_utils::date_time;
use diesel::{Insertable, Queryable};
use time::PrimitiveDateTime;

use crate::schema::report_schedule;

#[derive(Clone, Debug, Queryable)]
#[diesel(table_name = report_schedule)]
pub struct ReportSchedule {
    pub id: String,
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
        profile_id: String,
        config_id: String,
        scheduler_job_id: String,
        schedule_data: ReportScheduleData,
    ) -> Self {
        let now = date_time::now();

        Self {
            id,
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
