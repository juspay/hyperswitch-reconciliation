use api_models::linking_processor::{LinkingProcessorStatusResponse, LinkingTriggerResponse};
use common_enums::LinkingProcessorStatus;
use common_types::entry_linking::{
    status::DomainEntryLinkingStatus, EntryLinkingData, EntryLinkingDataV1,
};
use common_utils::auth::AuthContext;
use diesel_models::entry::EntryUpdate;
use recon_env::logging;
use tokio::sync::watch;

use storage_impl::{
    account::AccountReadInterface,
    entry::{EntryReadInterface, EntryWriteInterface},
};

use crate::{
    domain::linking_processor::process_entry_linking_core,
    errors::{
        conversions::StorageErrorExt,
        linking_processor::{LinkingProcessorError, LinkingProcessorResponse},
    },
    routes::AppState,
    types::ApplicationResponse,
};

pub async fn set_processor_status(
    state: AppState,
    status: LinkingProcessorStatus,
) -> LinkingProcessorResponse<()> {
    state
        .linking_processor_status
        .send(status)
        .map_err(|_| LinkingProcessorError::InternalServerError)?;

    Ok(ApplicationResponse::StatusOk)
}

pub async fn get_processor_status(
    state: &AppState,
) -> LinkingProcessorResponse<LinkingProcessorStatusResponse> {
    let current_status = *state.linking_processor_status.borrow();

    Ok(ApplicationResponse::json(LinkingProcessorStatusResponse {
        status: current_status,
    }))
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

pub async fn linking_processor(
    state: AppState,
    mut status: watch::Receiver<LinkingProcessorStatus>,
) {
    logging::info!("Linking processor task started");

    // One poll per batch; the batch runs one entry after another, in poll order, as before.
    const BATCH_SIZE: u16 = 50;
    loop {
        let current_status = *status.borrow_and_update();
        match current_status {
            LinkingProcessorStatus::Running => {
                logging::info!("Linking processor is running...");

                let listed = recon_env::probe::timed(
                    "linking loop list pending",
                    state.store.list_linking_pending_entries(BATCH_SIZE),
                )
                .await;
                match listed {
                    Ok(entries) if entries.is_empty() => {
                        if recon_env::probe::has_data() {
                            recon_env::probe::flush("linking processor");
                        }
                        logging::info!("No pending entries to link, sleeping...");
                        tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
                    }
                    Ok(entries) => {
                        logging::info!("Found {} linking pending entries", entries.len());

                        let futures: Vec<_> = entries
                            .into_iter()
                            .map(|entry| {
                                let state_clone = state.clone();
                                async move {
                                    let label = format!(
                                        "linking entry total | {} {:?}",
                                        entry.account_id, entry.status
                                    );
                                    let started = std::time::Instant::now();
                                    let result = Box::pin(async move {
                                        process_entry_linking_core(&state_clone, entry).await
                                    })
                                    .await;
                                    let outcome = match &result {
                                        Ok(api_models::linking_processor::LinkingTriggerResponse::Success) => "linked".to_string(),
                                        Ok(other) => format!("{other:?}").chars().take(60).collect(),
                                        Err(_) => "error".to_string(),
                                    };
                                    let elapsed = started.elapsed();
                                    recon_env::probe::record(format!("{label} {outcome}"), elapsed);
                                    recon_env::probe::sample(
                                        "linking",
                                        &format!("{}\t{outcome}", label.trim_start_matches("linking entry total | ")),
                                        elapsed,
                                    );
                                    result
                                }
                            })
                            .collect();

                        for future in futures {
                            future.await;
                        }
                    }
                    Err(e) => {
                        logging::error!("Failed to list entries pending to be linked: {}", e);
                        tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
                    }
                }
            }
            LinkingProcessorStatus::Stopped => {
                if recon_env::probe::has_data() {
                    recon_env::probe::flush("linking processor (stopped)");
                }
                logging::info!("Linking processor is stopped, waiting for status change...");

                if status.changed().await.is_err() {
                    logging::error!("Linking processor channel closed, exiting");
                    break;
                }
            }
        }
    }
}
