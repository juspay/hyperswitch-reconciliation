use api_models::flow_processor::{
    FlowProcessorStatusRequest, FlowProcessorStatusResponse, FlowTriggerResponse,
};
use common_types::flow::{
    status::DomainEntryLinkFlowStatus, EntryLinkFlowData, EntryLinkFlowDataV1,
};
use common_utils::{auth::AuthContext, errors::ReportSwitchExt};
use diesel_models::entry_link::EntryLinkUpdate;
use recon_domain_models::entry_link::DomainEntryLink;

use storage_impl::entry_link::{EntryLinkReadInterface, EntryLinkWriteInterface};

use crate::{
    domain::flow_processor::process_entry_link_core,
    errors::{
        conversions::StorageErrorExt,
        flow_processor::{FlowProcessorError, FlowProcessorResponse},
    },
    routes::AppState,
    types::ApplicationResponse,
    utils::lane_processor::{apply_processor_status_request, processor_status_response},
};

pub async fn set_processor_status(
    state: AppState,
    request: FlowProcessorStatusRequest,
) -> FlowProcessorResponse<()> {
    apply_processor_status_request(&state.flow_processor, request).switch()?;

    Ok(ApplicationResponse::StatusOk)
}

pub async fn get_processor_status(
    state: &AppState,
) -> FlowProcessorResponse<FlowProcessorStatusResponse> {
    let processor_status = processor_status_response(&state.flow_processor).switch()?;

    Ok(ApplicationResponse::json(processor_status))
}

pub async fn enqueue_entry_link(
    state: AppState,
    entry_link_id: String,
    auth_context: AuthContext,
) -> FlowProcessorResponse<()> {
    let entry_link = DomainEntryLink::from(
        state
            .store
            .find_entry_link_by_profile_and_id(&auth_context.profile_id, &entry_link_id)
            .await
            .to_not_found_response(|| FlowProcessorError::EntryLinkNotFound)?,
    );

    if !entry_link.flow_status.is_enqueuable() {
        return Err(FlowProcessorError::InvalidEntryLinkFlowStatus {
            current_status: entry_link.flow_status,
            expected_statuses: DomainEntryLinkFlowStatus::iter()
                .filter(|status| status.is_enqueuable())
                .collect(),
        }
        .into());
    }

    state
        .store
        .update_entry_link_by_id(
            &entry_link_id,
            EntryLinkUpdate::FlowUpdate {
                data: EntryLinkFlowData::V1(EntryLinkFlowDataV1::Pending),
            },
        )
        .await
        .to_not_found_response(|| FlowProcessorError::EntryLinkNotFound)?;

    Ok(ApplicationResponse::StatusOk)
}

pub async fn process_entry_link(
    state: AppState,
    entry_link_id: String,
) -> FlowProcessorResponse<FlowTriggerResponse> {
    let entry_link = DomainEntryLink::from(
        state
            .store
            .find_entry_link_by_id(&entry_link_id)
            .await
            .to_not_found_response(|| FlowProcessorError::EntryLinkNotFound)?,
    );

    if entry_link.flow_status != DomainEntryLinkFlowStatus::Pending {
        return Err(FlowProcessorError::InvalidEntryLinkFlowStatus {
            current_status: entry_link.flow_status,
            expected_statuses: vec![DomainEntryLinkFlowStatus::Pending],
        }
        .into());
    }

    let response = process_entry_link_core(&state, entry_link).await?;
    Ok(ApplicationResponse::json(response))
}
