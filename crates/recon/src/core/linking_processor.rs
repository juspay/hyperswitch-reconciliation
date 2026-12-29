use api_models::linking_processor::{
    LinkingProcessorStatusRequest, LinkingProcessorStatusResponse, LinkingTriggerResponse,
    VoidLinkingRequest,
};
use common_types::entry_linking::{
    status::DomainEntryLinkingStatus, EntryLinkingData, EntryLinkingDataV1, LinkingVoidData,
    LinkingVoidDataV1,
};
use common_utils::{auth::AuthContext, errors::ReportSwitchExt};
use diesel_models::entry::{Entry, EntryUpdate};

use storage_impl::{
    account::AccountReadInterface,
    entry::{EntryReadInterface, EntryWriteInterface},
};

use crate::{
    domain::linking_processor::process_entry_linking_core,
    errors::{
        conversions::StorageErrorExt,
        linking_processor::{
            LinkingProcessorError, LinkingProcessorResponse, LinkingProcessorResult,
        },
    },
    routes::AppState,
    types::ApplicationResponse,
    utils::lane_processor::{apply_processor_status_request, processor_status_response},
};

pub async fn set_processor_status(
    state: AppState,
    request: LinkingProcessorStatusRequest,
) -> LinkingProcessorResponse<()> {
    apply_processor_status_request(&state.linking_processor, request).switch()?;

    Ok(ApplicationResponse::StatusOk)
}

pub async fn get_processor_status(
    state: &AppState,
) -> LinkingProcessorResponse<LinkingProcessorStatusResponse> {
    let processor_status = processor_status_response(&state.linking_processor).switch()?;

    Ok(ApplicationResponse::json(processor_status))
}

pub async fn enqueue_entry(
    state: AppState,
    entry_id: String,
    auth_context: AuthContext,
) -> LinkingProcessorResponse<()> {
    let entry = state
        .store
        .find_entry_by_id(&entry_id)
        .await
        .to_not_found_response(|| LinkingProcessorError::EntryNotFound)?;

    state
        .store
        .find_account_by_profile_id_and_account_id(&auth_context.profile_id, &entry.account_id)
        .await
        .to_not_found_response(|| LinkingProcessorError::EntryNotFound)?;

    let linking_status = DomainEntryLinkingStatus::from(entry.linking_status);
    if !linking_status.is_enqueuable() {
        return Err(LinkingProcessorError::InvalidEntryLinkingStatus {
            current_status: linking_status,
            expected_statuses: DomainEntryLinkingStatus::iter()
                .filter(|status| status.is_enqueuable())
                .collect(),
        }
        .into());
    }

    state
        .store
        .update_entry_by_id(
            &entry_id,
            EntryUpdate::LinkingUpdate {
                data: EntryLinkingData::V1(EntryLinkingDataV1::Pending),
            },
        )
        .await
        .to_not_found_response(|| LinkingProcessorError::EntryNotFound)?;

    Ok(ApplicationResponse::StatusOk)
}

pub async fn void_entry_linking(
    state: AppState,
    entry_id: String,
    request: VoidLinkingRequest,
    auth_context: AuthContext,
) -> LinkingProcessorResponse<()> {
    let entry = state
        .store
        .find_entry_by_id(&entry_id)
        .await
        .to_not_found_response(|| LinkingProcessorError::EntryNotFound)?;

    state
        .store
        .find_account_by_profile_id_and_account_id(&auth_context.profile_id, &entry.account_id)
        .await
        .to_not_found_response(|| LinkingProcessorError::EntryNotFound)?;

    let linking_status = DomainEntryLinkingStatus::from(entry.linking_status);
    void_entry_linking_core(&state, entry, request.reason, auth_context.user_id)
        .await?
        .ok_or_else(|| LinkingProcessorError::InvalidEntryLinkingStatus {
            current_status: linking_status,
            expected_statuses: DomainEntryLinkingStatus::iter()
                .filter(DomainEntryLinkingStatus::is_voidable)
                .collect(),
        })?;

    Ok(ApplicationResponse::StatusOk)
}

pub async fn void_entry_linking_core(
    state: &AppState,
    entry: Entry,
    reason: Option<String>,
    modified_by: Option<String>,
) -> LinkingProcessorResult<Option<Entry>> {
    if !DomainEntryLinkingStatus::from(entry.linking_status).is_voidable() {
        return Ok(None);
    }

    let void_entry = state
        .store
        .update_entry_by_id(
            &entry.id,
            EntryUpdate::LinkingUpdate {
                data: EntryLinkingData::V1(EntryLinkingDataV1::Void(LinkingVoidData::V1(
                    LinkingVoidDataV1 {
                        reason,
                        modified_by,
                    },
                ))),
            },
        )
        .await
        .to_not_found_response(|| LinkingProcessorError::EntryNotFound)?;

    Ok(Some(void_entry))
}

pub async fn process_entry(
    state: AppState,
    entry_id: String,
) -> LinkingProcessorResponse<LinkingTriggerResponse> {
    let entry = state
        .store
        .find_entry_by_id(&entry_id)
        .await
        .to_not_found_response(|| LinkingProcessorError::EntryNotFound)?;

    let linking_status = DomainEntryLinkingStatus::from(entry.linking_status);
    if linking_status != DomainEntryLinkingStatus::Pending {
        return Err(LinkingProcessorError::InvalidEntryLinkingStatus {
            current_status: linking_status,
            expected_statuses: vec![DomainEntryLinkingStatus::Pending],
        }
        .into());
    }

    let response = process_entry_linking_core(&state, entry).await?;
    Ok(ApplicationResponse::json(response))
}
