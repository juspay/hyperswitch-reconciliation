use common_enums::{DieselEntryLinkFlowStatus, EntryLinkStatus};
use common_types::flow::{EntryLinkFlowData, EntryLinkFlowDataV1};
use common_utils::{date_time, id_generation::generate_id_with_default_len};
use diesel::{AsChangeset, Insertable, Queryable};
use time::PrimitiveDateTime;

use crate::schema::entry_link;

#[derive(Clone, Debug, Queryable)]
#[diesel(table_name = entry_link)]
pub struct DieselEntryLink {
    pub id: String,
    pub profile_id: String,
    pub account_id: String,
    pub link_config_id: String,
    pub transaction_entry_id: String,
    pub confirmation_entry_id: String,
    pub status: EntryLinkStatus,
    pub created_at: PrimitiveDateTime,
    pub last_modified_at: PrimitiveDateTime,
    pub flow_status: Option<DieselEntryLinkFlowStatus>,
    pub flow_data: Option<EntryLinkFlowData>,
}

#[derive(Clone, Debug, Insertable)]
#[diesel(table_name = entry_link)]
pub struct EntryLinkNew {
    pub id: String,
    pub profile_id: String,
    pub account_id: String,
    pub link_config_id: String,
    pub transaction_entry_id: String,
    pub confirmation_entry_id: String,
    pub status: EntryLinkStatus,
    pub created_at: PrimitiveDateTime,
    pub last_modified_at: PrimitiveDateTime,
    pub flow_status: Option<DieselEntryLinkFlowStatus>,
    pub flow_data: Option<EntryLinkFlowData>,
}

impl EntryLinkNew {
    pub fn new(
        profile_id: String,
        account_id: String,
        link_config_id: String,
        transaction_entry_id: String,
        confirmation_entry_id: String,
        status: EntryLinkStatus,
    ) -> Self {
        let now = date_time::now();
        let flow_data = EntryLinkFlowData::V1(EntryLinkFlowDataV1::Pending);

        Self {
            id: generate_id_with_default_len("elink"),
            profile_id,
            account_id,
            link_config_id,
            transaction_entry_id,
            confirmation_entry_id,
            status,
            created_at: now,
            last_modified_at: now,
            flow_status: Some((&flow_data).into()),
            flow_data: Some(flow_data),
        }
    }
}

#[derive(Debug, AsChangeset)]
#[diesel(table_name = entry_link)]
pub struct EntryLinkUpdateInternal {
    pub flow_status: Option<DieselEntryLinkFlowStatus>,
    pub flow_data: Option<EntryLinkFlowData>,
    pub last_modified_at: PrimitiveDateTime,
}

#[derive(Debug, Clone)]
pub enum EntryLinkUpdate {
    FlowUpdate { data: EntryLinkFlowData },
}

impl From<EntryLinkUpdate> for EntryLinkUpdateInternal {
    fn from(update: EntryLinkUpdate) -> Self {
        match update {
            EntryLinkUpdate::FlowUpdate { data } => Self {
                flow_status: Some((&data).into()),
                flow_data: Some(data),
                last_modified_at: date_time::now(),
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum WalkDirection {
    Upstream,
    Downstream,
}

#[derive(Debug, Clone)]
pub struct TransactionEdgeRow {
    pub upstream_transaction_id: String,
    pub downstream_transaction_id: String,
    pub link_config_id: String,
}
