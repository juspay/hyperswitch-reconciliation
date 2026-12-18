use api_models::flow_processor::{FlowProcessorStatusResponse, FlowTriggerResponse};
use common_enums::FlowProcessorStatus;
use common_types::flow::{
    status::DomainEntryLinkFlowStatus, EntryLinkFlowData, EntryLinkFlowDataV1,
};
use common_utils::auth::AuthContext;
use diesel_models::entry_link::EntryLinkUpdate;
use recon_domain_models::entry_link::DomainEntryLink;
use recon_env::logging;
use tokio::sync::watch;

use storage_impl::entry_link::{EntryLinkReadInterface, EntryLinkWriteInterface};

use crate::{
    domain::flow_processor::process_entry_link_core,
    errors::{
        conversions::StorageErrorExt,
        flow_processor::{FlowProcessorError, FlowProcessorResponse},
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

    crate::domain::flow_processor::edge_cache::forget_edges();
    let response = process_entry_link_core(&state, entry_link).await?;
    crate::domain::flow_processor::edge_cache::write_processed_marks(&state)
        .await
        .to_not_found_response(|| FlowProcessorError::EntryLinkNotFound)?;
    Ok(ApplicationResponse::json(response))
}

pub async fn flow_processor(state: AppState, mut status: watch::Receiver<FlowProcessorStatus>) {
    logging::info!("Flow processor task started");

    // One poll per batch; the batch runs one entry after another, in poll order, as before.
    const BATCH_SIZE: u16 = 500;
    loop {
        let current_status = *status.borrow_and_update();
        match current_status {
            FlowProcessorStatus::Running => {
                logging::info!("Flow processor is running...");

                let listed = recon_env::probe::timed(
                    "flow loop list pending",
                    state.store.list_flow_pending_entry_links(BATCH_SIZE),
                )
                .await;
                match listed {
                    Ok(entry_links) if entry_links.is_empty() => {
                        if recon_env::probe::has_data() {
                            recon_env::probe::flush("flow processor");
                        }
                        logging::info!("No pending entry links to process, sleeping...");
                        tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
                    }
                    Ok(entry_links) => {
                        logging::info!("Found {} flow pending entry links", entry_links.len());
                        crate::domain::flow_processor::edge_cache::forget_edges();
                        let confirmation_entry_ids = entry_links
                            .iter()
                            .map(|entry_link| entry_link.confirmation_entry_id.clone())
                            .collect();
                        if let Err(e) = crate::domain::flow_processor::edge_cache::read_confirmation_entries(
                            &state,
                            confirmation_entry_ids,
                        )
                        .await
                        {
                            logging::error!("Failed to read the batch's confirmation entries: {:?}", e);
                        }
                        if let Err(e) = crate::domain::flow_processor::edge_cache::read_upstream_edges_of_batch(
                            &state,
                            &entry_links,
                        )
                        .await
                        {
                            logging::error!("Failed to read the batch's upstream edges: {:?}", e);
                        }

                        let futures: Vec<_> = entry_links
                            .into_iter()
                            .map(|entry_link| {
                                let state_clone = state.clone();
                                async move {
                                    let started = std::time::Instant::now();
                                    let link_config_id = entry_link.link_config_id.clone();
                                    let result = recon_env::probe::timed(
                                        "flow entry link total",
                                        Box::pin(async move {
                                            process_entry_link_core(
                                                &state_clone,
                                                DomainEntryLink::from(entry_link),
                                            )
                                            .await
                                        }),
                                    )
                                    .await;
                                    recon_env::probe::sample("flow", &link_config_id, started.elapsed());
                                    result
                                }
                            })
                            .collect();

                        for future in futures {
                            future.await;
                        }
                        if let Err(e) =
                            crate::domain::flow_processor::edge_cache::write_processed_marks(&state).await
                        {
                            logging::error!("Failed to mark entry links processed: {:?}", e);
                        }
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
                if recon_env::probe::has_data() {
                    recon_env::probe::flush("flow processor (stopped)");
                }
                logging::info!("Flow processor is stopped, waiting for status change...");

                if status.changed().await.is_err() {
                    logging::error!("Flow processor channel closed, exiting");
                    break;
                }
            }
        }
    }
}
