use api_models::recon_engine::{
    ReconProcessorStatusRequest, ReconProcessorStatusResponse, ReconTriggerResponse,
};
use common_types::staging_entry::status::DomainStagingEntryStatus;
use common_utils::errors::ReportSwitchExt;

use crate::{
    domain::recon_engine::process_staging_entry_core_v2,
    errors::{conversions::StorageErrorExt, recon_engine::ReconEngineResponse, ReconEngineError},
    routes::AppState,
    types::ApplicationResponse,
    utils::lane_processor::{apply_processor_status_request, processor_status_response},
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
    request: ReconProcessorStatusRequest,
) -> ReconEngineResponse<()> {
    apply_processor_status_request(&state.recon_processor, request).switch()?;

    Ok(ApplicationResponse::StatusOk)
}

pub async fn get_processor_status(
    state: &AppState,
) -> ReconEngineResponse<ReconProcessorStatusResponse> {
    let processor_status = processor_status_response(&state.recon_processor).switch()?;

    Ok(ApplicationResponse::json(processor_status))
}
