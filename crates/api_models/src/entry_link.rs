use common_enums::EntryLinkStatus;
use common_types::flow::{status::DomainEntryLinkFlowStatus, EntryLinkFlowData};
use serde::{Deserialize, Serialize};
use time::PrimitiveDateTime;
use utoipa::ToSchema;

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
pub struct GetEntryLinkResponse {
    pub entry_link_id: String,
    pub profile_id: String,
    pub account_id: String,
    pub link_config_id: String,
    pub transaction_entry_id: String,
    pub confirmation_entry_id: String,
    pub status: EntryLinkStatus,
    pub flow_status: DomainEntryLinkFlowStatus,
    pub flow_data: EntryLinkFlowData,
    #[serde(with = "common_utils::custom_serde::iso8601")]
    pub created_at: PrimitiveDateTime,
    #[serde(with = "common_utils::custom_serde::iso8601")]
    pub last_modified_at: PrimitiveDateTime,
}
