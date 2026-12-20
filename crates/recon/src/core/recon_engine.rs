use api_models::recon_engine::{
    ProcessorActivityResponse, ProcessorStatusRequest, ProcessorStatusResponse,
    ReconTriggerResponse, MAX_ACTIVE_LANES,
};
use common_enums::{DieselStagingEntryStatus, ReconProcessingMode};
use common_types::staging_entry::status::DomainStagingEntryStatus;
use error_stack::ResultExt;
use recon_env::logging;
use tokio::sync::watch;

use crate::{
    domain::recon_engine::{
        lane_scheduler::LaneScheduler,
        lane_work::StagingEntryLaneWork,
        process_staging_entry_core_v2,
        processor_settings::{ProcessorSwitches, ReconProcessorActivity},
    },
    errors::{conversions::StorageErrorExt, recon_engine::ReconEngineResponse, ReconEngineError},
    routes::AppState,
    types::ApplicationResponse,
    utils::recon_engine::{duration_from_millis, lane_to_api_response, whole_millis},
};

pub async fn process_staging_entry(
    state: AppState,
    id: String,
) -> ReconEngineResponse<ReconTriggerResponse> {
    // Admin-only processing is profile-independent; the entry supplies its own scope.
    let staging_entry = state
        .store
        .find_staging_entry_by_id(id.clone())
        .await
        .to_not_found_response(|| ReconEngineError::StagingEntryNotFound { id: id.clone() })?;

    // Check if the staging entry is in a processable state
    match DomainStagingEntryStatus::from(staging_entry.status) {
        DomainStagingEntryStatus::Pending | DomainStagingEntryStatus::NeedsManualReview(_) => {}
        DomainStagingEntryStatus::Processed => {
            return Err(ReconEngineError::StagingEntryAlreadyProcessed { id }.into());
        }
        DomainStagingEntryStatus::Void => {
            return Err(ReconEngineError::StagingEntryVoided { id }.into());
        }
        DomainStagingEntryStatus::Archived => {
            return Err(ReconEngineError::StagingEntryArchived { id }.into());
        }
    }

    let response = Box::pin(process_staging_entry_core_v2(&state, staging_entry, true)).await?;

    Ok(ApplicationResponse::json(response))
}

/// Force processes a staging entry, bypassing duplicate detection
/// Used for manual approval of entries in NeedsManualReview status due to duplicates
pub async fn process_duplicate_staging_entry(
    state: AppState,
    id: String,
) -> ReconEngineResponse<ReconTriggerResponse> {
    // Admin-only processing is profile-independent; the entry supplies its own scope.
    let staging_entry = state
        .store
        .find_staging_entry_by_id(id.clone())
        .await
        .to_not_found_response(|| ReconEngineError::StagingEntryNotFound { id: id.clone() })?;

    // Validate that staging entry represents a duplicate condition that can be force processed
    if !staging_entry.data.is_duplicate() {
        return Err(ReconEngineError::InvalidForDuplicateProcessing { id }.into());
    }

    // Process the staging entry using core logic with duplicate check bypass
    let response = Box::pin(process_staging_entry_core_v2(&state, staging_entry, false)).await?;

    Ok(ApplicationResponse::json(response))
}

pub async fn set_processor_status(
    state: AppState,
    request: ProcessorStatusRequest,
) -> ReconEngineResponse<()> {
    if !state.recon_processor.processor_is_alive() {
        return Err(ReconEngineError::InternalServerError.into());
    }
    if let Some(max_active_lanes) = request.max_active_lanes {
        if max_active_lanes.get() > MAX_ACTIVE_LANES {
            return Err(ReconEngineError::InvalidProcessorSettings {
                reason: format!("max_active_lanes cannot be more than {MAX_ACTIVE_LANES}"),
            }
            .into());
        }
    }

    state.recon_processor.update_settings(|settings| {
        if let Some(status) = request.status {
            settings.status = status;
        }
        if let Some(processing_mode) = request.processing_mode {
            settings.processing_mode = processing_mode;
        }
        if let Some(max_active_lanes) = request.max_active_lanes {
            settings.max_active_lanes = usize::from(max_active_lanes.get());
        }
        if let Some(idle_poll_interval) = request.idle_poll_interval_ms {
            settings.idle_poll_interval = duration_from_millis(idle_poll_interval);
        }
        if let Some(discovery_interval) = request.discovery_interval_ms {
            settings.discovery_interval = duration_from_millis(discovery_interval);
        }
        if let Some(min_discovery_gap) = request.min_discovery_gap_ms {
            settings.min_discovery_gap = duration_from_millis(min_discovery_gap);
        }
        if let Some(lane_turn_budget) = request.lane_turn_budget_ms {
            settings.lane_turn_budget = duration_from_millis(lane_turn_budget);
        }
    });

    Ok(ApplicationResponse::StatusOk)
}

pub async fn get_processor_status(
    state: &AppState,
) -> ReconEngineResponse<ProcessorStatusResponse> {
    let settings = state.recon_processor.settings();
    let activity = state.recon_processor.activity();
    let max_active_lanes = u16::try_from(settings.max_active_lanes)
        .change_context(ReconEngineError::InternalServerError)?;
    let lanes_waiting = u64::try_from(activity.lanes_waiting)
        .change_context(ReconEngineError::InternalServerError)?;

    Ok(ApplicationResponse::json(ProcessorStatusResponse {
        status: settings.status,
        processing_mode: settings.processing_mode,
        max_active_lanes,
        idle_poll_interval_ms: whole_millis(settings.idle_poll_interval)?,
        discovery_interval_ms: whole_millis(settings.discovery_interval)?,
        min_discovery_gap_ms: whole_millis(settings.min_discovery_gap)?,
        lane_turn_budget_ms: whole_millis(settings.lane_turn_budget)?,
        activity: ProcessorActivityResponse {
            lanes_being_worked: activity
                .lanes_being_worked
                .iter()
                .map(lane_to_api_response)
                .collect(),
            lanes_waiting,
            last_discovery_at: activity.last_discovery_at,
        },
    }))
}

pub async fn recon_processor_v2(
    state: AppState,
    mut switches: ProcessorSwitches,
    activity: watch::Sender<ReconProcessorActivity>,
) {
    logging::info!("Recon processor task started");

    loop {
        if !switches.is_running() {
            logging::info!("Recon processor is stopped, waiting for status change...");
            if switches.wait_for_settings_change().await.is_err() {
                logging::error!("Recon processor channel closed, exiting");
                break;
            }
            continue;
        }

        match switches.current().processing_mode {
            ReconProcessingMode::Global => {
                process_oldest_pending_staging_entry(&state, &mut switches).await;
            }
            ReconProcessingMode::Lanes => {
                logging::info!("Recon processor is running in lanes mode");
                LaneScheduler::new(
                    StagingEntryLaneWork::new(state.clone()),
                    switches.clone(),
                    activity.clone(),
                )
                .run_while_lanes_are_enabled()
                .await;
            }
        }
    }

    logging::info!("Recon processor task exiting");
}

/// Ends early when a setting changes, so that stopping or switching mode takes effect
/// at once instead of after the pause.
async fn pause_until_settings_change(switches: &mut ProcessorSwitches) {
    let idle_poll_interval = switches.current().idle_poll_interval;

    tokio::select! {
        () = tokio::time::sleep(idle_poll_interval) => {}
        Ok(()) = switches.wait_for_settings_change() => {}
    }
}

async fn process_oldest_pending_staging_entry(state: &AppState, switches: &mut ProcessorSwitches) {
    const BATCH_SIZE: u16 = 1; // Keep 1 for now due to transaction/confirmation race safety

    logging::info!("Recon processor is running...");
    // Reduced batch size to 1 to prevent race conditions between transaction and confirmation processing
    // When both are processed concurrently, confirmations may not find expected entries created by transactions
    match state
        .store
        .list_all_staging_entries(Some(DieselStagingEntryStatus::Pending), BATCH_SIZE)
        .await
    {
        Ok(staging_entries) if staging_entries.is_empty() => {
            logging::info!("No pending staging entries to process, sleeping...");
            // Wait a bit before next iteration if empty
            pause_until_settings_change(switches).await;
        }
        Ok(staging_entries) => {
            logging::info!("Found {} pending staging entries", staging_entries.len());

            // Process each staging entry individually
            let futures: Vec<_> = staging_entries
                .into_iter()
                .map(|staging_entry| {
                    let state_clone = state.clone();
                    async move {
                        Box::pin(async move {
                            process_staging_entry_core_v2(&state_clone, staging_entry, true).await
                        })
                        .await
                    }
                })
                .collect();

            // Wait for all entries to complete
            futures::future::join_all(futures).await;
        }
        Err(e) => {
            logging::error!("Failed to list staging entries: {}", e);
            // Wait a bit before next iteration if error
            pause_until_settings_change(switches).await;
        }
    }
}
