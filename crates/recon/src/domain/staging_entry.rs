use std::collections::HashMap;

use common_types::staging_entry::StagingEntryListFiltersV2;
use time::PrimitiveDateTime;

pub const STAGING_ENTRY_LIST_DEFAULT_LIMIT: u16 = 10;
pub const STAGING_ENTRY_LIST_MAX_LIMIT: u16 = 50;

#[derive(Debug, Clone)]
pub struct StagingEntryRetryJob {
    pub filters: StagingEntryListFiltersV2,
    pub reason: Option<String>,
    pub modified_by: Option<String>,
    pub total_entries: u64,
    pub created_at: PrimitiveDateTime,
}

/// In-progress retry jobs keyed by profile id, held in memory until Invokr backs them
pub type StagingEntryRetryJobs = HashMap<String, StagingEntryRetryJob>;
