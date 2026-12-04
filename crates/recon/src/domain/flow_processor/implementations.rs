use std::collections::{BTreeSet, HashMap, HashSet};

use common_types::flow::{
    EntryLinkFlowData, EntryLinkFlowDataV1, FlowConfigData, FlowNode, FlowPayload, FlowPayloadV1,
};
use diesel_models::{
    connection::WriteConnection,
    entry_link::{DieselEntryLink, EntryLinkUpdate, TransactionEdgeRow, WalkDirection},
    errors::DatabaseError,
    flow_config::FlowConfig,
    link_config::LinkConfigListFilter,
    transaction_flow::{DieselTransactionFlow, TransactionFlowNew, TransactionFlowUpdate},
};
use error_stack::{Report, ResultExt};
use recon_domain_models::entry_link::DomainEntryLink;
use recon_env::logging;
use storage_impl::{
    entry_link::EntryLinkReadInterface, link_config::LinkConfigReadInterface,
    transaction::TransactionReadInterface, transaction_flow::TransactionFlowReadInterface,
};

use crate::{
    domain::flow_processor::{
        EntryLinkFlowContext, ExtendedTransactionFlow, FlowProcessingError, FlowProcessingResult,
        FlowProcessor,
    },
    routes::AppState,
};

use self::flow_paths::{diff_flow_paths, list_complete_paths, FlowPath};

pub mod flow_paths;

impl FlowProcessor for DomainEntryLink {
    async fn create_context(
        &self,
        state: &AppState,
        flow_configs: Vec<FlowConfig>,
        upstream_transaction_id: &str,
        downstream_transaction_id: &str,
    ) -> FlowProcessingResult<EntryLinkFlowContext> {
        let is_repeated_link = state
            .store
            .exists_processed_entry_link_between_transactions(
                &self.link_config_id,
                upstream_transaction_id,
                downstream_transaction_id,
            )
            .await
            .change_context(FlowProcessingError::DatabaseError)?;

        if is_repeated_link {
            logging::info!(
                "Entry link {} repeats a processed link from transaction {} to {}",
                self.id,
                upstream_transaction_id,
                downstream_transaction_id
            );
            return Ok(EntryLinkFlowContext::default());
        }

        let mut transaction_rules = TransactionRules::default();
        transaction_rules
            .load(
                state,
                &[
                    upstream_transaction_id.to_owned(),
                    downstream_transaction_id.to_owned(),
                ],
            )
            .await?;

        let transaction_rule_ids_by_link_config: HashMap<String, String> = state
            .store
            .list_link_configs_by_profile_id(&self.profile_id, LinkConfigListFilter::default())
            .await
            .change_context(FlowProcessingError::DatabaseError)?
            .into_iter()
            .map(|link_config| (link_config.id, link_config.transaction_rule_id))
            .collect();

        let mut context = EntryLinkFlowContext::default();
        for flow_config in &flow_configs {
            FlowGraph::new(flow_config, &transaction_rule_ids_by_link_config)
                .add_flow_changes(
                    state,
                    &mut transaction_rules,
                    upstream_transaction_id,
                    &mut context,
                )
                .await?;
        }

        Ok(context)
    }

    async fn process_context(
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

        conn.transaction(|conn| async move {
            TransactionFlowNew::bulk_insert_chunked(&conn, context.new_transaction_flows)
                .await
                .map_err(|e| {
                    logging::error!("Failed to bulk insert transaction flows: {:?}", e);
                    *e.current_context()
                })?;

            for extended_transaction_flow in context.extended_transaction_flows {
                DieselTransactionFlow::update_by_id(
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

            DieselEntryLink::update_by_id(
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

#[derive(Default)]
struct TransactionRules(HashMap<String, String>);

impl TransactionRules {
    async fn load(
        &mut self,
        state: &AppState,
        transaction_ids: &[String],
    ) -> FlowProcessingResult<()> {
        let unknown_transaction_ids: Vec<String> = transaction_ids
            .iter()
            .filter(|transaction_id| !self.0.contains_key(transaction_id.as_str()))
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        if unknown_transaction_ids.is_empty() {
            return Ok(());
        }

        let transaction_rule_ids = state
            .store
            .list_transaction_rule_ids(&unknown_transaction_ids)
            .await
            .change_context(FlowProcessingError::DatabaseError)?;

        self.0.extend(
            transaction_rule_ids
                .into_iter()
                .map(|row| (row.transaction_id, row.rule_id)),
        );

        unknown_transaction_ids
            .iter()
            .try_for_each(|transaction_id| self.rule_id(transaction_id).map(|_| ()))
    }

    fn rule_id(&self, transaction_id: &str) -> FlowProcessingResult<&str> {
        self.0
            .get(transaction_id)
            .map(String::as_str)
            .ok_or_else(|| {
                Report::new(FlowProcessingError::InternalError(format!(
                    "Transaction not found for logical transaction id: {transaction_id}"
                )))
            })
    }
}

struct FlowGraph<'a> {
    flow_config: &'a FlowConfig,
    adjacency: &'a HashMap<String, Vec<String>>,
    transaction_rule_ids_by_link_config: &'a HashMap<String, String>,
    link_config_ids: Vec<String>,
}

impl<'a> FlowGraph<'a> {
    fn new(
        flow_config: &'a FlowConfig,
        transaction_rule_ids_by_link_config: &'a HashMap<String, String>,
    ) -> Self {
        let FlowConfigData::V1(config_data) = &flow_config.config_data;
        let link_config_ids = config_data
            .adjacency
            .values()
            .flatten()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        Self {
            flow_config,
            adjacency: &config_data.adjacency,
            transaction_rule_ids_by_link_config,
            link_config_ids,
        }
    }

    fn follows(
        &self,
        transaction_rules: &TransactionRules,
        edge: &TransactionEdgeRow,
    ) -> FlowProcessingResult<bool> {
        let upstream_rule_id = transaction_rules.rule_id(&edge.upstream_transaction_id)?;
        let downstream_rule_id = transaction_rules.rule_id(&edge.downstream_transaction_id)?;

        let is_listed_under_upstream_rule = self
            .adjacency
            .get(upstream_rule_id)
            .is_some_and(|link_config_ids| link_config_ids.contains(&edge.link_config_id));
        let lands_on_transaction_rule = self
            .transaction_rule_ids_by_link_config
            .get(&edge.link_config_id)
            .is_some_and(|transaction_rule_id| transaction_rule_id == downstream_rule_id);

        Ok(is_listed_under_upstream_rule && lands_on_transaction_rule)
    }

    async fn add_flow_changes(
        &self,
        state: &AppState,
        transaction_rules: &mut TransactionRules,
        upstream_transaction_id: &str,
        context: &mut EntryLinkFlowContext,
    ) -> FlowProcessingResult<()> {
        let anchor_transaction_ids = self
            .find_anchors(state, transaction_rules, upstream_transaction_id)
            .await?;

        if anchor_transaction_ids.is_empty() {
            return Ok(());
        }

        let mut stored_paths = self
            .list_stored_paths(state, &anchor_transaction_ids)
            .await?;
        let successors = self
            .walk_downstream(state, transaction_rules, &anchor_transaction_ids)
            .await?;

        for anchor_transaction_id in anchor_transaction_ids {
            let diff = diff_flow_paths(
                stored_paths
                    .remove(&anchor_transaction_id)
                    .unwrap_or_default(),
                list_complete_paths(&anchor_transaction_id, &successors),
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
        transaction_rules: &mut TransactionRules,
        upstream_transaction_id: &str,
    ) -> FlowProcessingResult<Vec<String>> {
        if transaction_rules.rule_id(upstream_transaction_id)? == self.flow_config.anchor_rule_id {
            return Ok(vec![upstream_transaction_id.to_owned()]);
        }

        let mut anchor_transaction_ids = BTreeSet::new();
        let mut visited_transaction_ids = HashSet::from([upstream_transaction_id.to_owned()]);
        let mut frontier = vec![upstream_transaction_id.to_owned()];

        while !frontier.is_empty() {
            let edges = state
                .store
                .list_transaction_edges(&frontier, &self.link_config_ids, WalkDirection::Upstream)
                .await
                .change_context(FlowProcessingError::DatabaseError)?;

            transaction_rules
                .load(state, &edge_transaction_ids(&edges))
                .await?;

            let mut next_frontier = Vec::new();
            for edge in edges {
                if !self.follows(transaction_rules, &edge)? {
                    continue;
                }

                if transaction_rules.rule_id(&edge.upstream_transaction_id)?
                    == self.flow_config.anchor_rule_id
                {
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
        transaction_rules: &mut TransactionRules,
        anchor_transaction_ids: &[String],
    ) -> FlowProcessingResult<HashMap<String, BTreeSet<String>>> {
        let mut successors: HashMap<String, BTreeSet<String>> = HashMap::new();
        let mut visited_transaction_ids: HashSet<String> =
            anchor_transaction_ids.iter().cloned().collect();
        let mut frontier = anchor_transaction_ids.to_vec();

        while !frontier.is_empty() {
            let edges = state
                .store
                .list_transaction_edges(&frontier, &self.link_config_ids, WalkDirection::Downstream)
                .await
                .change_context(FlowProcessingError::DatabaseError)?;

            transaction_rules
                .load(state, &edge_transaction_ids(&edges))
                .await?;

            let mut next_frontier = Vec::new();
            for edge in edges {
                if !self.follows(transaction_rules, &edge)? {
                    continue;
                }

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

fn edge_transaction_ids(edges: &[TransactionEdgeRow]) -> Vec<String> {
    edges
        .iter()
        .flat_map(|edge| {
            [
                edge.upstream_transaction_id.clone(),
                edge.downstream_transaction_id.clone(),
            ]
        })
        .collect()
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

#[cfg(test)]
mod tests {
    use common_types::flow::FlowConfigDataV1;
    use common_utils::date_time;

    use super::*;

    fn flow_config() -> FlowConfig {
        let now = date_time::now();

        FlowConfig {
            id: "flow_cfg_1".to_owned(),
            profile_id: "pro_1".to_owned(),
            name: "Payments".to_owned(),
            description: String::new(),
            anchor_rule_id: "rule_payment".to_owned(),
            config_data: FlowConfigData::V1(FlowConfigDataV1 {
                adjacency: HashMap::from([(
                    "rule_payment".to_owned(),
                    vec!["link_config_settlement".to_owned()],
                )]),
            }),
            is_active: true,
            created_at: now,
            last_modified_at: now,
        }
    }

    fn transaction_rule_ids_by_link_config() -> HashMap<String, String> {
        HashMap::from([(
            "link_config_settlement".to_owned(),
            "rule_settlement".to_owned(),
        )])
    }

    fn transaction_rules() -> TransactionRules {
        TransactionRules(HashMap::from([
            ("txn_payment".to_owned(), "rule_payment".to_owned()),
            ("txn_settlement".to_owned(), "rule_settlement".to_owned()),
            ("txn_refund".to_owned(), "rule_refund".to_owned()),
        ]))
    }

    fn edge(upstream_transaction_id: &str, downstream_transaction_id: &str) -> TransactionEdgeRow {
        TransactionEdgeRow {
            upstream_transaction_id: upstream_transaction_id.to_owned(),
            downstream_transaction_id: downstream_transaction_id.to_owned(),
            link_config_id: "link_config_settlement".to_owned(),
        }
    }

    #[test]
    fn follows_a_link_listed_under_its_source_rule_that_lands_on_its_link_config_rule() {
        let flow_config = flow_config();
        let transaction_rule_ids_by_link_config = transaction_rule_ids_by_link_config();
        let flow_graph = FlowGraph::new(&flow_config, &transaction_rule_ids_by_link_config);

        assert!(matches!(
            flow_graph.follows(&transaction_rules(), &edge("txn_payment", "txn_settlement")),
            Ok(true)
        ));
    }

    #[test]
    fn skips_a_link_that_lands_on_another_rule() {
        let flow_config = flow_config();
        let transaction_rule_ids_by_link_config = transaction_rule_ids_by_link_config();
        let flow_graph = FlowGraph::new(&flow_config, &transaction_rule_ids_by_link_config);

        assert!(matches!(
            flow_graph.follows(&transaction_rules(), &edge("txn_payment", "txn_refund")),
            Ok(false)
        ));
    }

    #[test]
    fn skips_a_link_not_listed_under_its_source_rule() {
        let flow_config = flow_config();
        let transaction_rule_ids_by_link_config = transaction_rule_ids_by_link_config();
        let flow_graph = FlowGraph::new(&flow_config, &transaction_rule_ids_by_link_config);

        assert!(matches!(
            flow_graph.follows(&transaction_rules(), &edge("txn_refund", "txn_settlement")),
            Ok(false)
        ));
    }
}
