use api_models::flow_processor::FlowTriggerResponse;
use common_types::flow::{
    EntryLinkFlowData, EntryLinkFlowDataV1, FlowFailureData, FlowFailureDataV1, FlowPayload,
};
use diesel_models::{
    entry_link::EntryLinkUpdate, flow_config::FlowConfig, transaction_flow::TransactionFlowNew,
};
use error_stack::{Report, ResultExt};
use recon_domain_models::entry_link::DomainEntryLink;
use recon_env::logging;
use thiserror::Error;

use storage_impl::{entry::EntryReadInterface, entry_link::EntryLinkWriteInterface};

use crate::{
    errors::flow_processor::{FlowProcessorError, FlowProcessorResult},
    process_flow_or_fail,
    routes::AppState,
};

pub mod edge_cache;
pub mod flow_orchestration;
pub mod implementations;

pub const MAX_FLOW_DEPTH: usize = 50;

#[derive(Debug, Clone, Error)]
pub enum FlowProcessingError {
    #[error("Internal error: {0}")]
    InternalError(String),

    #[error("Database error occurred")]
    DatabaseError,

    #[error("No flow config found for processing")]
    NoFlowConfigFound,

    #[error("Flow exceeds the maximum depth of {MAX_FLOW_DEPTH} transactions")]
    MaxFlowDepthExceeded,
}

type FlowProcessingResult<T> = Result<T, Report<FlowProcessingError>>;

pub async fn process_entry_link_core(
    state: &AppState,
    entry_link: DomainEntryLink,
) -> FlowProcessorResult<FlowTriggerResponse> {
    let flow_configs = process_flow_or_fail!(
        async { recon_env::probe::timed("flow 1 orchestration", flow_orchestration::flow_orchestration(state, &entry_link)).await },
        state,
        &entry_link
    );

    let confirmation_entry = recon_env::probe::timed(
        "flow 2 find confirmation entry",
        edge_cache::find_confirmation_entry(state, &entry_link.confirmation_entry_id),
    )
        .await
        .change_context(FlowProcessorError::InternalServerError)?;

    let flow_context = process_flow_or_fail!(
        async {
            recon_env::probe::timed("flow 3 create context", entry_link
                .create_flow_context(
                    state,
                    flow_configs,
                    &confirmation_entry.logical_transaction_id,
                ))
                .await
        },
        state,
        &entry_link
    );

    process_flow_or_fail!(
        async { recon_env::probe::timed("flow 4 write", entry_link.process_flow_context(state, flow_context)).await },
        state,
        &entry_link
    );

    Ok(FlowTriggerResponse::Success)
}

pub async fn process_flow_error_context(
    state: &AppState,
    error: Report<FlowProcessingError>,
    entry_link: &DomainEntryLink,
) -> FlowProcessorResult<String> {
    let _timer = recon_env::probe::timer(format!("flow 0 failure write ({:?})", error.current_context()));
    logging::error!(
        "Flow processing failed for entry link {}: {:?}",
        &entry_link.id,
        error
    );

    let flow_data = EntryLinkFlowData::V1(EntryLinkFlowDataV1::Failed(FlowFailureData::V1(
        FlowFailureDataV1 {
            error_type: error.current_context().clone().into(),
        },
    )));

    state
        .store
        .update_entry_link_by_id(
            &entry_link.id,
            EntryLinkUpdate::FlowUpdate { data: flow_data },
        )
        .await
        .change_context(FlowProcessorError::InternalServerError)?;

    Ok(error.to_string())
}

#[derive(Debug, Default)]
pub struct EntryLinkFlowContext {
    pub new_transaction_flows: Vec<TransactionFlowNew>,
    pub extended_transaction_flows: Vec<ExtendedTransactionFlow>,
}

#[derive(Debug)]
pub struct ExtendedTransactionFlow {
    pub transaction_flow_id: String,
    pub payload: FlowPayload,
}

pub trait EntryLinkProcessor {
    async fn create_flow_context(
        &self,
        state: &AppState,
        flow_configs: Vec<FlowConfig>,
        upstream_transaction_id: &str,
    ) -> FlowProcessingResult<EntryLinkFlowContext>;

    async fn process_flow_context(
        &self,
        state: &AppState,
        context: EntryLinkFlowContext,
    ) -> FlowProcessingResult<()>;
}
