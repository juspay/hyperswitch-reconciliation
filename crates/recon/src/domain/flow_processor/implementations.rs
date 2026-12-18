use std::collections::{BTreeSet, HashMap, HashSet};

use common_types::flow::{
    EntryLinkFlowData, EntryLinkFlowDataV1, FlowNode, FlowPayload, FlowPayloadV1,
};
use diesel_models::{
    connection::WriteConnection,
    entry_link::{EntryLink, EntryLinkUpdate, WalkDirection},
    errors::DatabaseError,
    flow_config::FlowConfig,
    transaction_flow::{TransactionFlow, TransactionFlowNew, TransactionFlowUpdate},
};
use error_stack::{Report, ResultExt};
use recon_domain_models::entry_link::DomainEntryLink;
use recon_env::logging;
use storage_impl::transaction_flow::TransactionFlowReadInterface;

use crate::{
    domain::flow_processor::{
        EntryLinkFlowContext, EntryLinkProcessor, ExtendedTransactionFlow, FlowProcessingError,
        FlowProcessingResult, MAX_FLOW_DEPTH,
    },
    routes::AppState,
};

use self::flow_paths::{diff_flow_paths, list_complete_paths, FlowPath};

pub mod flow_paths;

impl EntryLinkProcessor for DomainEntryLink {
    async fn create_flow_context(
        &self,
        state: &AppState,
        flow_configs: Vec<FlowConfig>,
        upstream_transaction_id: &str,
    ) -> FlowProcessingResult<EntryLinkFlowContext> {
        let mut context = EntryLinkFlowContext::default();
        for flow_config in &flow_configs {
            FlowGraph::new(flow_config)
                .add_flow_changes(
                    state,
                    upstream_transaction_id,
                    &self.link_config_id,
                    &mut context,
                )
                .await?;
        }

        Ok(context)
    }

    async fn process_flow_context(
        &self,
        state: &AppState,
        context: EntryLinkFlowContext,
    ) -> FlowProcessingResult<()> {
        let conn =
            state
                .store
                .write_conn()
                .await
                .change_context(FlowProcessingError::InternalError(
                    "Failed to get database connection".to_string(),
                ))?;
        let entry_link_id = self.id.clone();
        if context.new_transaction_flows.is_empty() && context.extended_transaction_flows.is_empty() {
            super::edge_cache::mark_processed_at_end_of_batch(entry_link_id);
            return Ok(());
        }

        conn.transaction(|conn| async move {
            TransactionFlowNew::bulk_insert_chunked(&conn, context.new_transaction_flows)
                .await
                .map_err(|e| {
                    logging::error!("Failed to bulk insert transaction flows: {:?}", e);
                    *e.current_context()
                })?;

            for extended_transaction_flow in context.extended_transaction_flows {
                TransactionFlow::update_by_id(
                    &conn,
                    &extended_transaction_flow.transaction_flow_id,
                    TransactionFlowUpdate::PayloadUpdate {
                        payload: extended_transaction_flow.payload,
                    }
                    .into(),
                )
                .await
                .map_err(|e| {
                    logging::error!("Failed to extend transaction flow: {:?}", e);
                    *e.current_context()
                })?;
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
}

struct FlowGraph<'a> {
    flow_config: &'a FlowConfig,
    link_config_ids: Vec<String>,
    anchor_link_config_ids: &'a [String],
}

impl<'a> FlowGraph<'a> {
    fn new(flow_config: &'a FlowConfig) -> Self {
        Self {
            flow_config,
            link_config_ids: flow_config.config_data.link_config_ids(),
            anchor_link_config_ids: flow_config
                .config_data
                .link_config_ids_under_rule(&flow_config.anchor_rule_id),
        }
    }

    fn links_from_anchor(&self, link_config_id: &str) -> bool {
        self.anchor_link_config_ids
            .iter()
            .any(|anchor_link_config_id| anchor_link_config_id == link_config_id)
    }

    async fn add_flow_changes(
        &self,
        state: &AppState,
        upstream_transaction_id: &str,
        link_config_id: &str,
        context: &mut EntryLinkFlowContext,
    ) -> FlowProcessingResult<()> {
        let anchor_transaction_ids = self
            .find_anchors(state, upstream_transaction_id, link_config_id)
            .await?;

        if anchor_transaction_ids.is_empty() {
            return Ok(());
        }

        let mut stored_paths = self
            .list_stored_paths(state, &anchor_transaction_ids)
            .await?;
        let successors = self.walk_downstream(state, &anchor_transaction_ids).await?;

        for anchor_transaction_id in anchor_transaction_ids {
            let diff = diff_flow_paths(
                stored_paths
                    .remove(&anchor_transaction_id)
                    .unwrap_or_default(),
                list_complete_paths(&anchor_transaction_id, &successors)?,
            );

            for transaction_flow_id in diff.unmatched {
                logging::warn!(
                    "Transaction flow {} of flow config {} matches no path recomputed for anchor {}",
                    transaction_flow_id,
                    self.flow_config.id,
                    anchor_transaction_id
                );
            }

            for (transaction_flow_id, path) in diff.extended {
                context
                    .extended_transaction_flows
                    .push(ExtendedTransactionFlow {
                        transaction_flow_id,
                        payload: flow_payload(path)?,
                    });
            }

            for path in diff.inserted {
                context.new_transaction_flows.push(TransactionFlowNew::new(
                    self.flow_config.profile_id.clone(),
                    self.flow_config.id.clone(),
                    anchor_transaction_id.clone(),
                    flow_payload(path)?,
                ));
            }
        }

        Ok(())
    }

    async fn find_anchors(
        &self,
        state: &AppState,
        upstream_transaction_id: &str,
        link_config_id: &str,
    ) -> FlowProcessingResult<Vec<String>> {
        if self.links_from_anchor(link_config_id) {
            return Ok(vec![upstream_transaction_id.to_owned()]);
        }

        let mut anchor_transaction_ids = BTreeSet::new();
        let mut visited_transaction_ids = HashSet::from([upstream_transaction_id.to_owned()]);
        let mut frontier = vec![upstream_transaction_id.to_owned()];
        let mut depth = 0;

        while !frontier.is_empty() {
            depth += 1;
            if depth > MAX_FLOW_DEPTH {
                return Err(Report::new(FlowProcessingError::MaxFlowDepthExceeded));
            }

            let edges = super::edge_cache::list_transaction_edges(
                state,
                &frontier,
                &self.link_config_ids,
                WalkDirection::Upstream,
            )
            .await
                .change_context(FlowProcessingError::DatabaseError)?;

            let mut next_frontier = Vec::new();
            for edge in edges {
                if self.links_from_anchor(&edge.link_config_id) {
                    anchor_transaction_ids.insert(edge.upstream_transaction_id);
                } else if visited_transaction_ids.insert(edge.upstream_transaction_id.clone()) {
                    next_frontier.push(edge.upstream_transaction_id);
                }
            }

            frontier = next_frontier;
        }

        Ok(anchor_transaction_ids.into_iter().collect())
    }

    async fn list_stored_paths(
        &self,
        state: &AppState,
        anchor_transaction_ids: &[String],
    ) -> FlowProcessingResult<HashMap<String, Vec<(String, FlowPath)>>> {
        let stored_transaction_flows = state
            .store
            .list_transaction_flows_by_config_and_anchors(
                &self.flow_config.id,
                anchor_transaction_ids,
            )
            .await
            .change_context(FlowProcessingError::DatabaseError)?;

        let mut stored_paths: HashMap<String, Vec<(String, FlowPath)>> = HashMap::new();
        for stored_transaction_flow in stored_transaction_flows {
            stored_paths
                .entry(stored_transaction_flow.anchor_transaction_id)
                .or_default()
                .push((
                    stored_transaction_flow.id,
                    flow_path(stored_transaction_flow.payload),
                ));
        }

        Ok(stored_paths)
    }

    async fn walk_downstream(
        &self,
        state: &AppState,
        anchor_transaction_ids: &[String],
    ) -> FlowProcessingResult<HashMap<String, BTreeSet<String>>> {
        let mut successors: HashMap<String, BTreeSet<String>> = HashMap::new();
        let mut visited_transaction_ids: HashSet<String> =
            anchor_transaction_ids.iter().cloned().collect();
        let mut frontier = anchor_transaction_ids.to_vec();
        let mut depth = 0;

        while !frontier.is_empty() {
            depth += 1;
            if depth > MAX_FLOW_DEPTH {
                return Err(Report::new(FlowProcessingError::MaxFlowDepthExceeded));
            }

            let edges = super::edge_cache::list_transaction_edges(
                state,
                &frontier,
                &self.link_config_ids,
                WalkDirection::Downstream,
            )
            .await
                .change_context(FlowProcessingError::DatabaseError)?;

            let mut next_frontier = Vec::new();
            for edge in edges {
                if visited_transaction_ids.insert(edge.downstream_transaction_id.clone()) {
                    next_frontier.push(edge.downstream_transaction_id.clone());
                }

                successors
                    .entry(edge.upstream_transaction_id)
                    .or_default()
                    .insert(edge.downstream_transaction_id);
            }

            frontier = next_frontier;
        }

        Ok(successors)
    }
}

fn flow_path(payload: FlowPayload) -> FlowPath {
    let FlowPayload::V1(payload) = payload;

    payload
        .nodes
        .into_iter()
        .map(|node| node.logical_transaction_id)
        .collect()
}

fn flow_payload(path: FlowPath) -> FlowProcessingResult<FlowPayload> {
    let nodes = path
        .into_iter()
        .enumerate()
        .map(|(index, logical_transaction_id)| {
            u16::try_from(index)
                .map(|index| FlowNode {
                    index,
                    logical_transaction_id,
                })
                .change_context(FlowProcessingError::InternalError(
                    "Flow path is longer than a flow payload can hold".to_string(),
                ))
        })
        .collect::<FlowProcessingResult<Vec<_>>>()?;

    Ok(FlowPayload::V1(FlowPayloadV1 { nodes }))
}
