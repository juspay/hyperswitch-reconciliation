//! What the flow processor reads and writes once per batch of entry links instead of once per link.
//!
//! Edges of the flow graph already read in the current batch:
//! Every entry link walks the graph of its flow to the anchors and back, so links of one large
//! group read the same edges again and again. Entry links are only added by linking; a link added
//! after an edge was cached is itself pending, and its flows are recomputed when it is processed.
//! The flow processor forgets the edges at the start of every batch.
//!
//! The confirmation entries of the batch are read in one query, and links whose processing changes
//! no flow are marked processed together at the end of the batch. A link left pending by a crash
//! is processed again, which changes nothing.

use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
};

use common_types::flow::{EntryLinkFlowData, EntryLinkFlowDataV1, ListFlowConfigsFilters};
use diesel_models::{
    entry::Entry,
    entry_link::{EntryLink, EntryLinkUpdate, TransactionEdgeRow, WalkDirection},
    StorageResult,
};
use storage_impl::{
    entry::EntryReadInterface, entry_link::EntryLinkReadInterface,
    flow_config::FlowConfigReadInterface,
};

use crate::{domain::flow_processor::MAX_FLOW_DEPTH, routes::AppState};

static EDGES: Mutex<Option<HashMap<String, Vec<TransactionEdgeRow>>>> = Mutex::new(None);
static CONFIRMATION_ENTRIES: Mutex<Option<HashMap<String, Entry>>> = Mutex::new(None);
static PROCESSED_WITHOUT_CHANGES: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn forget_edges() {
    if let Ok(mut edges) = EDGES.lock() {
        *edges = None;
    }
    if let Ok(mut entries) = CONFIRMATION_ENTRIES.lock() {
        *entries = None;
    }
}

pub async fn read_confirmation_entries(state: &AppState, entry_ids: Vec<String>) -> StorageResult<()> {
    let entries = state.store.list_entries_by_ids(entry_ids).await?;
    if let Ok(mut cached) = CONFIRMATION_ENTRIES.lock() {
        *cached = Some(entries.into_iter().map(|entry| (entry.id.clone(), entry)).collect());
    }
    Ok(())
}

pub async fn find_confirmation_entry(state: &AppState, entry_id: &str) -> StorageResult<Entry> {
    let cached = CONFIRMATION_ENTRIES
        .lock()
        .ok()
        .and_then(|entries| entries.as_ref().and_then(|entries| entries.get(entry_id).cloned()));
    match cached {
        Some(entry) => Ok(entry),
        None => state.store.find_entry_by_id(entry_id).await,
    }
}

pub fn mark_processed_at_end_of_batch(entry_link_id: String) {
    if let Ok(mut ids) = PROCESSED_WITHOUT_CHANGES.lock() {
        ids.push(entry_link_id);
    }
}

pub async fn write_processed_marks(state: &AppState) -> StorageResult<()> {
    let ids = PROCESSED_WITHOUT_CHANGES
        .lock()
        .map(|mut ids| std::mem::take(&mut *ids))
        .unwrap_or_default();
    if ids.is_empty() {
        return Ok(());
    }
    let conn = state.store.write_conn().await?;
    EntryLink::update_many_by_ids(
        &conn,
        ids,
        EntryLinkUpdate::FlowUpdate {
            data: EntryLinkFlowData::V1(EntryLinkFlowDataV1::Processed),
        }
        .into(),
    )
    .await
    .map(|_| ())
}

fn edge_key(direction: WalkDirection, link_config_ids: &[String], transaction_id: &str) -> String {
    format!("{direction:?}|{}|{transaction_id}", link_config_ids.join(","))
}

/// The transaction an edge is reached from when walking in `direction`.
fn walked_from(edge: &TransactionEdgeRow, direction: WalkDirection) -> &str {
    match direction {
        WalkDirection::Upstream => &edge.downstream_transaction_id,
        WalkDirection::Downstream => &edge.upstream_transaction_id,
    }
}

/// Same rows as `list_transaction_edges` for the whole frontier; only transactions not seen in
/// this batch are queried.
pub async fn list_transaction_edges(
    state: &AppState,
    frontier: &[String],
    link_config_ids: &[String],
    direction: WalkDirection,
) -> StorageResult<Vec<TransactionEdgeRow>> {
    let unseen: Vec<String> = {
        let edges = EDGES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        frontier
            .iter()
            .filter(|transaction_id| {
                !edges.as_ref().is_some_and(|edges| {
                    edges.contains_key(&edge_key(direction, link_config_ids, transaction_id))
                })
            })
            .cloned()
            .collect()
    };

    if !unseen.is_empty() {
        let rows = state
            .store
            .list_transaction_edges(&unseen, link_config_ids, direction)
            .await?;
        let mut by_transaction: HashMap<String, Vec<TransactionEdgeRow>> = unseen
            .iter()
            .map(|transaction_id| (edge_key(direction, link_config_ids, transaction_id), Vec::new()))
            .collect();
        for row in rows {
            let key = edge_key(direction, link_config_ids, walked_from(&row, direction));
            by_transaction.entry(key).or_default().push(row);
        }
        let mut edges = EDGES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        edges.get_or_insert_with(HashMap::new).extend(by_transaction);
    }

    let edges = EDGES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    Ok(frontier
        .iter()
        .filter_map(|transaction_id| {
            edges
                .as_ref()
                .and_then(|edges| edges.get(&edge_key(direction, link_config_ids, transaction_id)))
        })
        .flatten()
        .cloned()
        .collect())
}

/// Walks upstream from the confirmation transactions of the whole batch at once, one edge query per
/// depth for all links together, so each link's own walk to its anchors finds its edges cached.
/// Call after `read_confirmation_entries`.
pub async fn read_upstream_edges_of_batch(state: &AppState, entry_links: &[EntryLink]) -> StorageResult<()> {
    let mut starts_by_profile: HashMap<String, HashSet<String>> = HashMap::new();
    {
        let entries = CONFIRMATION_ENTRIES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        for entry_link in entry_links {
            if let Some(entry) = entries.as_ref().and_then(|entries| entries.get(&entry_link.confirmation_entry_id)) {
                starts_by_profile
                    .entry(entry_link.profile_id.clone())
                    .or_default()
                    .insert(entry.logical_transaction_id.clone());
            }
        }
    }

    for (profile_id, starts) in starts_by_profile {
        let flow_configs = state
            .store
            .list_flow_configs_by_profile_id(
                &profile_id,
                ListFlowConfigsFilters { is_active: Some(true), rule_id: None },
            )
            .await?;
        for flow_config in flow_configs {
            let link_config_ids = flow_config.config_data.link_config_ids();
            let mut seen: HashSet<String> = starts.clone();
            let mut frontier: Vec<String> = starts.iter().cloned().collect();
            for _depth in 0..MAX_FLOW_DEPTH {
                if frontier.is_empty() {
                    break;
                }
                let edges = list_transaction_edges(state, &frontier, &link_config_ids, WalkDirection::Upstream).await?;
                frontier = edges
                    .into_iter()
                    .map(|edge| edge.upstream_transaction_id)
                    .filter(|transaction_id| seen.insert(transaction_id.clone()))
                    .collect();
            }
        }
    }
    Ok(())
}
