use api_models::flow_processor::{
    FlowProcessorStatusResponse, FlowTriggerResponse, VoidFlowRequest,
};
use common_enums::FlowProcessorStatus;
use common_types::flow::{
    status::DomainEntryLinkFlowStatus, EntryLinkFlowData, EntryLinkFlowDataV1, FlowVoidData,
    FlowVoidDataV1,
};
use common_utils::auth::AuthContext;
use diesel_models::entry_link::{EntryLink, EntryLinkUpdate};
use recon_domain_models::entry_link::DomainEntryLink;
use recon_env::logging;
use tokio::sync::watch;

use storage_impl::entry_link::{EntryLinkReadInterface, EntryLinkWriteInterface};

use crate::{
    domain::flow_processor::process_entry_link_core,
    errors::{
        conversions::StorageErrorExt,
        flow_processor::{FlowProcessorError, FlowProcessorResponse, FlowProcessorResult},
    },
    routes::AppState,
    types::ApplicationResponse,
};

pub async fn set_processor_status(
    state: AppState,
    status: FlowProcessorStatus,
) -> FlowProcessorResponse<()> {
    state
        .flow_processor_status
        .send(status)
        .map_err(|_| FlowProcessorError::InternalServerError)?;

    Ok(ApplicationResponse::StatusOk)
}

pub async fn get_processor_status(
    state: &AppState,
) -> FlowProcessorResponse<FlowProcessorStatusResponse> {
    let current_status = *state.flow_processor_status.borrow();

    Ok(ApplicationResponse::json(FlowProcessorStatusResponse {
        status: current_status,
    }))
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

pub async fn void_entry_link_flow(
    state: AppState,
    entry_link_id: String,
    request: VoidFlowRequest,
    auth_context: AuthContext,
) -> FlowProcessorResponse<()> {
    let entry_link = state
        .store
        .find_entry_link_by_profile_and_id(&auth_context.profile_id, &entry_link_id)
        .await
        .to_not_found_response(|| FlowProcessorError::EntryLinkNotFound)?;

    let flow_status = DomainEntryLinkFlowStatus::from(entry_link.flow_status);
    void_entry_link_flow_core(&state, entry_link, request.reason, auth_context.user_id)
        .await?
        .ok_or_else(|| FlowProcessorError::InvalidEntryLinkFlowStatus {
            current_status: flow_status,
            expected_statuses: DomainEntryLinkFlowStatus::iter()
                .filter(DomainEntryLinkFlowStatus::is_voidable)
                .collect(),
        })?;

    Ok(ApplicationResponse::StatusOk)
}

pub async fn void_entry_link_flow_core(
    state: &AppState,
    entry_link: EntryLink,
    reason: Option<String>,
    modified_by: Option<String>,
) -> FlowProcessorResult<Option<EntryLink>> {
    if !DomainEntryLinkFlowStatus::from(entry_link.flow_status).is_voidable() {
        return Ok(None);
    }

    let void_entry_link = state
        .store
        .update_entry_link_by_id(
            &entry_link.id,
            EntryLinkUpdate::FlowUpdate {
                data: EntryLinkFlowData::V1(EntryLinkFlowDataV1::Void(FlowVoidData::V1(
                    FlowVoidDataV1 {
                        reason,
                        modified_by,
                    },
                ))),
            },
        )
        .await
        .to_not_found_response(|| FlowProcessorError::EntryLinkNotFound)?;

    Ok(Some(void_entry_link))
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

pub async fn flow_processor(state: AppState, mut status: watch::Receiver<FlowProcessorStatus>) {
    logging::info!("Flow processor task started");

    const BATCH_SIZE: u16 = 1;
    loop {
        let current_status = *status.borrow_and_update();
        match current_status {
            FlowProcessorStatus::Running => {
                logging::info!("Flow processor is running...");

                match state.store.list_flow_pending_entry_links(BATCH_SIZE).await {
                    Ok(entry_links) if entry_links.is_empty() => {
                        logging::info!("No pending entry links to process, sleeping...");
                        tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
                    }
                    Ok(entry_links) => {
                        logging::info!("Found {} flow pending entry links", entry_links.len());

                        let futures: Vec<_> = entry_links
                            .into_iter()
                            .map(|entry_link| {
                                let state_clone = state.clone();
                                async move {
                                    Box::pin(async move {
                                        process_entry_link_core(
                                            &state_clone,
                                            DomainEntryLink::from(entry_link),
                                        )
                                        .await
                                    })
                                    .await
                                }
                            })
                            .collect();

                        futures::future::join_all(futures).await;
                    }
                    Err(e) => {
                        logging::error!(
                            "Failed to list entry links pending flow processing: {}",
                            e
                        );
                        tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
                    }
                }
            }
            FlowProcessorStatus::Stopped => {
                logging::info!("Flow processor is stopped, waiting for status change...");

                if status.changed().await.is_err() {
                    logging::error!("Flow processor channel closed, exiting");
                    break;
                }
            }
        }
    }
}
