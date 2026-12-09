use api_models::flow_processor::{
    FlowProcessorStatusRequest, FlowProcessorStatusResponse, FlowProcessorStatusUpdateQuery,
    FlowProcessorStatusUpdateResponse, FlowStatusContext, FlowTriggerResponse,
};
use common_enums::FlowProcessorStatus;
use common_types::flow::{
    status::DomainEntryLinkFlowStatus, EntryLinkFlowData, EntryLinkFlowDataV1,
};
use common_utils::auth::AuthContext;
use diesel_models::entry_link::EntryLinkUpdate;
use error_stack::ResultExt;
use recon_domain_models::entry_link::DomainEntryLink;
use recon_env::logging;
use tokio::sync::watch;

use storage_impl::entry_link::{EntryLinkReadInterface, EntryLinkWriteInterface};

use crate::{
    domain::flow_processor::{failed_flow_data, process_entry_link_core, FlowProcessingError},
    errors::{
        conversions::StorageErrorExt,
        flow_processor::{FlowProcessorError, FlowProcessorResponse, FlowProcessorResult},
    },
    routes::AppState,
    types::ApplicationResponse,
};

const NULL_FLOW_UPDATE_LIMIT: u16 = 5000;

pub async fn set_processor_status(
    state: AppState,
    request: FlowProcessorStatusRequest,
    query: FlowProcessorStatusUpdateQuery,
) -> FlowProcessorResponse<FlowProcessorStatusUpdateResponse> {
    let next_cursor = match request.flow_status_context {
        Some(context) => {
            update_null_flow_status(&state, context, request.cursor, query.limit).await?
        }
        None => None,
    };

    if let Some(status) = request.status {
        state
            .flow_processor_status
            .send(status)
            .map_err(|_| FlowProcessorError::InternalServerError)?;
    }

    Ok(ApplicationResponse::json(
        FlowProcessorStatusUpdateResponse { next_cursor },
    ))
}

async fn update_null_flow_status(
    state: &AppState,
    context: FlowStatusContext,
    cursor: Option<String>,
    limit: Option<u16>,
) -> FlowProcessorResult<Option<String>> {
    let failure = match context {
        FlowStatusContext::NoFlowConfigFound => FlowProcessingError::NoFlowConfigFound,
    };

    let entry_link_ids = state
        .store
        .update_null_entry_link_flow(
            cursor,
            failed_flow_data(failure),
            limit
                .unwrap_or(NULL_FLOW_UPDATE_LIMIT)
                .clamp(1, NULL_FLOW_UPDATE_LIMIT),
        )
        .await
        .change_context(FlowProcessorError::InternalServerError)?;
    logging::info!(
        "Set flow status on {} entry links for {context:?}",
        entry_link_ids.len()
    );

    Ok(entry_link_ids.last().cloned())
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
