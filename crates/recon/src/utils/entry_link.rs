use api_models::entry_link::GetEntryLinkResponse;
use recon_domain_models::entry_link::DomainEntryLink;

pub trait EntryLinkExt {
    fn to_api_response(self) -> GetEntryLinkResponse;
}

impl EntryLinkExt for DomainEntryLink {
    fn to_api_response(self) -> GetEntryLinkResponse {
        GetEntryLinkResponse {
            entry_link_id: self.id,
            profile_id: self.profile_id,
            account_id: self.account_id,
            link_config_id: self.link_config_id,
            transaction_entry_id: self.transaction_entry_id,
            confirmation_entry_id: self.confirmation_entry_id,
            status: self.status,
            flow_status: self.flow_status,
            flow_data: self.flow_data,
            created_at: self.created_at,
            last_modified_at: self.last_modified_at,
        }
    }
}
