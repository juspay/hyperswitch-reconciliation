use api_models::entry_link::GetEntryLinkResponse;
use recon_domain_models::entry_link::DomainEntryLink;
use storage_impl::entry_link::EntryLinkReadInterface;

use crate::{
    errors::{
        conversions::StorageErrorExt,
        entry_link::{EntryLinkError, EntryLinkResponse},
    },
    routes::AppState,
    types::ApplicationResponse,
    utils::entry_link::EntryLinkExt,
};

pub async fn get_entry_link_by_id(
    state: &AppState,
    entry_link_id: &str,
) -> EntryLinkResponse<GetEntryLinkResponse> {
    let entry_link = state
        .store
        .find_entry_link_by_id(entry_link_id)
        .await
        .to_not_found_response(|| EntryLinkError::EntryLinkNotFound {
            entry_link_id: entry_link_id.to_owned(),
        })?;

    Ok(ApplicationResponse::json(
        DomainEntryLink::from(entry_link).to_api_response(),
    ))
}
