use common_enums::EntryLinkStatus;
use common_types::flow::{
    status::DomainEntryLinkFlowStatus, EntryLinkFlowData, EntryLinkFlowDataV1, FlowFailureData,
    FlowFailureDataV1, FlowProcessingErrorType, FlowProcessingErrorTypeV1,
};
use diesel_models::entry_link::EntryLink as DieselEntryLink;
use time::PrimitiveDateTime;

#[derive(Clone, Debug, serde::Serialize)]
pub struct DomainEntryLink {
    pub id: String,
    pub profile_id: String,
    pub account_id: String,
    pub link_config_id: String,
    pub transaction_entry_id: String,
    pub confirmation_entry_id: String,
    pub status: EntryLinkStatus,
    pub created_at: PrimitiveDateTime,
    pub last_modified_at: PrimitiveDateTime,
    pub flow_status: DomainEntryLinkFlowStatus,
    pub flow_data: EntryLinkFlowData,
}

impl From<DieselEntryLink> for DomainEntryLink {
    fn from(item: DieselEntryLink) -> Self {
        let flow_data = item.flow_data.unwrap_or_else(default_flow_data);
        let flow_status = item
            .flow_status
            .map(DomainEntryLinkFlowStatus::from)
            .unwrap_or_else(|| DomainEntryLinkFlowStatus::from(&flow_data));

        Self {
            id: item.id,
            profile_id: item.profile_id,
            account_id: item.account_id,
            link_config_id: item.link_config_id,
            transaction_entry_id: item.transaction_entry_id,
            confirmation_entry_id: item.confirmation_entry_id,
            status: item.status,
            created_at: item.created_at,
            last_modified_at: item.last_modified_at,
            flow_status,
            flow_data,
        }
    }
}

fn default_flow_data() -> EntryLinkFlowData {
    EntryLinkFlowData::V1(EntryLinkFlowDataV1::Failed(FlowFailureData::V1(
        FlowFailureDataV1 {
            error_type: FlowProcessingErrorType::V1(FlowProcessingErrorTypeV1::InternalError {
                message: "Entry link has no flow data".to_string(),
            }),
        },
    )))
}
