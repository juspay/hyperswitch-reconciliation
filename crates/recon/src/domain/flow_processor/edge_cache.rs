//! Edges of the flow graph already read in the current batch of entry links.
//!
//! Every entry link walks the graph of its flow to the anchors and back, so links of one large
//! group read the same edges again and again. Entry links are only added by linking; a link added
//! after an edge was cached is itself pending, and its flows are recomputed when it is processed.
//! The flow processor forgets the edges at the start of every batch.

use std::{collections::HashMap, sync::Mutex};

use diesel_models::{
    entry_link::{TransactionEdgeRow, WalkDirection},
    StorageResult,
};
use storage_impl::entry_link::EntryLinkReadInterface;

use crate::routes::AppState;

static EDGES: Mutex<Option<HashMap<String, Vec<TransactionEdgeRow>>>> = Mutex::new(None);

pub fn forget_edges() {
    if let Ok(mut edges) = EDGES.lock() {
        *edges = None;
    }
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
