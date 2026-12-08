use api_models::flow_processor::FlowTriggerResponse;
use common_types::flow::{
    EntryLinkFlowData, EntryLinkFlowDataV1, FlowFailureData, FlowFailureDataV1, FlowPayload,
};
use diesel_models::{
    connection::WriteConnection,
    entry_link::{EntryLink, EntryLinkUpdate},
    errors::DatabaseError,
    flow_config::FlowConfig,
    transaction_flow::TransactionFlowNew,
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
        async { flow_orchestration::flow_orchestration(state, &entry_link).await },
        state,
        &entry_link
    );

    let confirmation_entry = state
        .store
        .find_entry_by_id(&entry_link.confirmation_entry_id)
        .await
        .change_context(FlowProcessorError::InternalServerError)?;

    let flow_contexts = process_flow_or_fail!(
        async {
            create_flow_contexts(
                state,
                &flow_configs,
                &entry_link,
                &confirmation_entry.logical_transaction_id,
            )
            .await
        },
        state,
        &entry_link
    );

    process_flow_or_fail!(
        async { process_flow_contexts(state, &entry_link, flow_contexts).await },
        state,
        &entry_link
    );

    Ok(FlowTriggerResponse::Success)
}

async fn create_flow_contexts(
    state: &AppState,
    flow_configs: &[FlowConfig],
    entry_link: &DomainEntryLink,
    upstream_transaction_id: &str,
) -> FlowProcessingResult<Vec<EntryLinkFlowContext>> {
    let mut flow_contexts = Vec::with_capacity(flow_configs.len());
    for flow_config in flow_configs {
        flow_contexts.push(
            flow_config
                .create_context(state, entry_link, upstream_transaction_id)
                .await?,
        );
    }

    Ok(flow_contexts)
}

async fn process_flow_contexts(
    state: &AppState,
    entry_link: &DomainEntryLink,
    flow_contexts: Vec<EntryLinkFlowContext>,
) -> FlowProcessingResult<()> {
    let conn =
        state
            .store
            .write_conn()
            .await
            .change_context(FlowProcessingError::InternalError(
                "Failed to get database connection".to_string(),
            ))?;
    let entry_link_id = entry_link.id.clone();

    conn.transaction(|conn| async move {
        for flow_context in flow_contexts {
            flow_context.process_context(&conn).await?;
        }

        EntryLink::update_by_id(
            &conn,
            &entry_link_id,
            EntryLinkUpdate::FlowUpdate {
                data: EntryLinkFlowData::V1(EntryLinkFlowDataV1::Processed),
            }
            .into(),
        )
        .await
        .map_err(|e| {
            logging::error!("Failed to mark entry link flow as processed: {:?}", e);
            *e.current_context()
        })?;

        Result::<_, DatabaseError>::Ok(())
    })
    .await
    .change_context(FlowProcessingError::DatabaseError)
}

pub async fn process_flow_error_context(
    state: &AppState,
    error: Report<FlowProcessingError>,
    entry_link: &DomainEntryLink,
) -> FlowProcessorResult<String> {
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

pub trait FlowProcessor {
    async fn create_context(
        &self,
        state: &AppState,
        entry_link: &DomainEntryLink,
        upstream_transaction_id: &str,
    ) -> FlowProcessingResult<EntryLinkFlowContext>;
}
