use std::{collections::HashSet, ops::Not};

use api_models::bulk_operations::{
    BulkOperationResultItem, FlowBulkAction, FlowBulkOperationRequest, FlowBulkSelection,
    LinkingBulkAction, LinkingBulkOperationRequest, LinkingBulkSelection, StagingEntryBulkAction,
    StagingEntryBulkOperationRequest, StagingEntryBulkSelection, TransactionBulkAction,
    TransactionBulkOperationRequest, TransactionBulkSelection,
};
use common_types::{
    entry_linking::ListLinkingEntriesFilters, flow::ListFlowEntryLinksFilters,
    staging_entry::ListStagingEntriesFilters,
};
use common_utils::auth::AuthContext;
use diesel_models::{
    entry::Entry, entry_link::EntryLink, staging_entry::StagingEntry, transaction::Transaction,
};
use error_stack::{Report, ResultExt};
use futures::StreamExt;
use storage_impl::{
    entry::EntryReadInterface,
    entry_link::{EntryLinkReadInterface, EntryLinkWriteInterface},
    transaction::TransactionReadInterface,
};

use crate::core::{flow_processor, linking_processor, staging_entry, transaction};
use crate::errors::bulk_operations::{BulkOperationError, BulkOperationResponse};
use crate::routes::AppState;
use crate::types::{
    transformers::{ForeignFrom, ForeignInto},
    ApplicationResponse,
};
use crate::utils::bulk_operations as bulk_operation_utils;

pub const MAX_BULK_RECORDS: usize = 500;
pub const MAX_CONCURRENT_OPERATIONS: usize = 10;

pub async fn execute_linking_bulk_operation(
    state: AppState,
    request: LinkingBulkOperationRequest,
    auth_context: AuthContext,
) -> BulkOperationResponse<Vec<BulkOperationResultItem>> {
    let mut results = Vec::new();
    let entries = match request.selection {
        LinkingBulkSelection::Ids { ids } => {
            let db_entries = state
                .store
                .list_entries_by_primary_ids_and_profile(
                    &ids,
                    &auth_context.profile_id,
                    Some(bulk_operation_utils::get_query_limit(MAX_BULK_RECORDS)?),
                )
                .await
                .change_context(BulkOperationError::InternalServerError)?;

            let found_ids: HashSet<String> =
                db_entries.iter().map(|entry| entry.id.clone()).collect();
            results.extend(ids.into_iter().filter_map(|id| {
                found_ids
                    .contains(&id)
                    .not()
                    .then_some(bulk_operation_utils::failed_result_item(
                        id,
                        "Entry not found".to_string(),
                        None,
                    ))
            }));
            db_entries
        }
        LinkingBulkSelection::Filters { filters } => state
            .store
            .list_linking_entries_by_profile_id(
                &auth_context.profile_id,
                ListLinkingEntriesFilters::foreign_from(filters),
                Some(bulk_operation_utils::get_query_limit(MAX_BULK_RECORDS)?),
            )
            .await
            .change_context(BulkOperationError::InternalServerError)?,
    };

    if entries.len() > MAX_BULK_RECORDS {
        return Err(Report::new(BulkOperationError::RecordLimitExceeded {
            max: MAX_BULK_RECORDS,
        }));
    }

    let (unique_entries, _entry_ids) = entries.into_iter().fold(
        (Vec::new(), HashSet::new()),
        |(mut unique, mut entry_ids), entry| {
            if entry_ids.insert(entry.id.clone()) {
                unique.push(entry);
            }
            (unique, entry_ids)
        },
    );

    results.extend(match request.action {
        LinkingBulkAction::Void { reason } => {
            bulk_linking_void_core(&state, unique_entries, reason, auth_context.user_id).await
        }
    });
    Ok(ApplicationResponse::json(results))
}

pub async fn execute_flow_bulk_operation(
    state: AppState,
    request: FlowBulkOperationRequest,
    auth_context: AuthContext,
) -> BulkOperationResponse<Vec<BulkOperationResultItem>> {
    let mut results = Vec::new();
    let entry_links = match request.selection {
        FlowBulkSelection::Ids { ids } => {
            let db_entry_links = state
                .store
                .list_entry_links_by_primary_ids_and_profile(
                    &ids,
                    &auth_context.profile_id,
                    Some(bulk_operation_utils::get_query_limit(MAX_BULK_RECORDS)?),
                )
                .await
                .change_context(BulkOperationError::InternalServerError)?;

            let found_ids: HashSet<String> = db_entry_links
                .iter()
                .map(|entry_link| entry_link.id.clone())
                .collect();
            results.extend(ids.into_iter().filter_map(|id| {
                found_ids
                    .contains(&id)
                    .not()
                    .then_some(bulk_operation_utils::failed_result_item(
                        id,
                        "Entry link not found".to_string(),
                        None,
                    ))
            }));
            db_entry_links
        }
        FlowBulkSelection::Filters { filters } => state
            .store
            .list_flow_entry_links_by_profile_id(
                &auth_context.profile_id,
                ListFlowEntryLinksFilters::foreign_from(filters),
                Some(bulk_operation_utils::get_query_limit(MAX_BULK_RECORDS)?),
            )
            .await
            .change_context(BulkOperationError::InternalServerError)?,
    };

    if entry_links.len() > MAX_BULK_RECORDS {
        return Err(Report::new(BulkOperationError::RecordLimitExceeded {
            max: MAX_BULK_RECORDS,
        }));
    }

    let (unique_entry_links, _entry_link_ids) = entry_links.into_iter().fold(
        (Vec::new(), HashSet::new()),
        |(mut unique, mut entry_link_ids), entry_link| {
            if entry_link_ids.insert(entry_link.id.clone()) {
                unique.push(entry_link);
            }
            (unique, entry_link_ids)
        },
    );

    results.extend(match request.action {
        FlowBulkAction::Void { reason } => {
            bulk_flow_void_core(&state, unique_entry_links, reason, auth_context.user_id).await
        }
    });
    Ok(ApplicationResponse::json(results))
}

pub async fn execute_staging_entry_bulk_operation(
    state: AppState,
    request: StagingEntryBulkOperationRequest,
    auth_context: AuthContext,
) -> Result<ApplicationResponse<Vec<BulkOperationResultItem>>, Report<BulkOperationError>> {
    let mut results = Vec::new();

    let staging_entries = match request.selection {
        StagingEntryBulkSelection::Ids { ids } => {
            let db_staging_entries = state
                .store
                .list_staging_entries_by_primary_ids_and_profile(
                    &ids,
                    &auth_context.profile_id,
                    Some(bulk_operation_utils::get_query_limit(MAX_BULK_RECORDS)?),
                )
                .await
                .change_context(BulkOperationError::InternalServerError)?;

            let found_ids: HashSet<String> = db_staging_entries
                .iter()
                .map(|entry| entry.id.clone())
                .collect();

            results.extend(ids.into_iter().filter_map(|id| {
                found_ids
                    .contains(&id)
                    .not()
                    .then_some(bulk_operation_utils::failed_result_item(
                        id,
                        "Staging Entry not found".to_string(),
                        None,
                    ))
            }));

            db_staging_entries
        }
        StagingEntryBulkSelection::Filters { filters } => state
            .store
            .list_staging_entries_by_profile_id(
                &auth_context.profile_id,
                ListStagingEntriesFilters::foreign_from(filters),
                Some(bulk_operation_utils::get_query_limit(MAX_BULK_RECORDS)?),
            )
            .await
            .change_context(BulkOperationError::InternalServerError)?
            .into_iter()
            .map(|view| view.staging_entry)
            .collect(),
    };

    if staging_entries.len() > MAX_BULK_RECORDS {
        return Err(Report::new(BulkOperationError::RecordLimitExceeded {
            max: MAX_BULK_RECORDS,
        }));
    }

    let (unique_staging_entries, _staging_entry_ids) = staging_entries.into_iter().fold(
        (Vec::new(), HashSet::new()),
        |(mut unique, mut staging_entry_ids), staging_entry| {
            if staging_entry_ids.insert(staging_entry.id.clone()) {
                unique.push(staging_entry);
            }
            (unique, staging_entry_ids)
        },
    );

    results.extend(match request.action {
        StagingEntryBulkAction::Void { reason } => {
            bulk_staging_entry_void_core(
                &state,
                unique_staging_entries,
                reason,
                auth_context.user_id,
            )
            .await
        }
    });

    Ok(ApplicationResponse::json(results))
}

pub async fn execute_transaction_bulk_operation(
    state: AppState,
    request: TransactionBulkOperationRequest,
    auth_context: AuthContext,
) -> Result<ApplicationResponse<Vec<BulkOperationResultItem>>, Report<BulkOperationError>> {
    let mut results = Vec::new();

    let transactions = match request.selection {
        TransactionBulkSelection::PendingEntryLinks(selection) => {
            let TransactionBulkAction::Void { reason } = request.action else {
                return Err(Report::new(
                    BulkOperationError::InvalidPendingEntryLinkAction,
                ));
            };
            let limit = i64::try_from(MAX_BULK_RECORDS)
                .change_context(BulkOperationError::InternalServerError)?;
            let ids = state
                .store
                .update_pending_entry_link_flows(
                    &auth_context.profile_id,
                    selection.link_config_id,
                    limit,
                    flow_processor::void_flow_update(reason, auth_context.user_id),
                )
                .await
                .change_context(BulkOperationError::InternalServerError)?;
            return Ok(ApplicationResponse::json(
                ids.into_iter()
                    .map(|id| bulk_operation_utils::success_result_item(id.clone(), id))
                    .collect(),
            ));
        }
        TransactionBulkSelection::Ids { ids } => {
            let db_transactions = state
                .store
                .list_transactions_by_primary_ids_and_profile(
                    &ids,
                    &auth_context.profile_id,
                    Some(bulk_operation_utils::get_query_limit(MAX_BULK_RECORDS)?),
                )
                .await
                .change_context(BulkOperationError::InternalServerError)?;

            let found_ids: HashSet<String> =
                db_transactions.iter().map(|txn| txn.id.clone()).collect();

            results.extend(ids.into_iter().filter_map(|id| {
                found_ids
                    .contains(&id)
                    .not()
                    .then_some(bulk_operation_utils::failed_result_item(
                        id,
                        "Transaction not found".to_string(),
                        None,
                    ))
            }));

            db_transactions
        }
        TransactionBulkSelection::Filters { filters } => state
            .store
            .list_with_accounts_and_entries(
                &auth_context.profile_id,
                filters.foreign_into(),
                Some(bulk_operation_utils::get_query_limit(MAX_BULK_RECORDS)?),
            )
            .await
            .change_context(BulkOperationError::InternalServerError)?
            .into_iter()
            .map(|view| view.transaction)
            .collect(),
    };

    if transactions.len() > MAX_BULK_RECORDS {
        return Err(Report::new(BulkOperationError::RecordLimitExceeded {
            max: MAX_BULK_RECORDS,
        }));
    }

    let (unique_transactions, _transaction_ids) = transactions.into_iter().fold(
        (Vec::new(), HashSet::new()),
        |(mut unique, mut transaction_ids), transaction| {
            if transaction_ids.insert(transaction.transaction_id.clone()) {
                unique.push(transaction);
            }
            (unique, transaction_ids)
        },
    );

    results.extend(match request.action {
        TransactionBulkAction::Void { reason } => {
            bulk_transaction_void_core(&state, unique_transactions, reason, auth_context.user_id)
                .await
        }
        TransactionBulkAction::ManualPost { reason } => {
            bulk_transaction_manual_post_core(
                &state,
                unique_transactions,
                reason,
                auth_context.user_id,
            )
            .await
        }
    });

    Ok(ApplicationResponse::json(results))
}

async fn bulk_linking_void_core(
    state: &AppState,
    entries: Vec<Entry>,
    reason: Option<String>,
    modified_by: Option<String>,
) -> Vec<BulkOperationResultItem> {
    futures::stream::iter(entries)
        .map(|entry| {
            let reason = reason.clone();
            let modified_by = modified_by.clone();
            async move {
                let entry_id = entry.id.clone();
                match linking_processor::void_entry_linking_core(state, entry, reason, modified_by)
                    .await
                {
                    Ok(Some(_)) => {
                        bulk_operation_utils::success_result_item(entry_id.clone(), entry_id)
                    }
                    Ok(None) => bulk_operation_utils::skipped_result_item(
                        entry_id.clone(),
                        "Entry linking is not voidable".to_string(),
                        entry_id,
                    ),
                    Err(error) => bulk_operation_utils::failed_result_item(
                        entry_id.clone(),
                        error.current_context().to_string(),
                        Some(entry_id),
                    ),
                }
            }
        })
        .buffer_unordered(MAX_CONCURRENT_OPERATIONS)
        .collect::<Vec<_>>()
        .await
}

async fn bulk_flow_void_core(
    state: &AppState,
    entry_links: Vec<EntryLink>,
    reason: Option<String>,
    modified_by: Option<String>,
) -> Vec<BulkOperationResultItem> {
    futures::stream::iter(entry_links)
        .map(|entry_link| {
            let reason = reason.clone();
            let modified_by = modified_by.clone();
            async move {
                let entry_link_id = entry_link.id.clone();
                match flow_processor::void_entry_link_flow_core(
                    state,
                    entry_link,
                    reason,
                    modified_by,
                )
                .await
                {
                    Ok(Some(_)) => bulk_operation_utils::success_result_item(
                        entry_link_id.clone(),
                        entry_link_id,
                    ),
                    Ok(None) => bulk_operation_utils::skipped_result_item(
                        entry_link_id.clone(),
                        "Entry link flow processing is not voidable".to_string(),
                        entry_link_id,
                    ),
                    Err(error) => bulk_operation_utils::failed_result_item(
                        entry_link_id.clone(),
                        error.current_context().to_string(),
                        Some(entry_link_id),
                    ),
                }
            }
        })
        .buffer_unordered(MAX_CONCURRENT_OPERATIONS)
        .collect::<Vec<_>>()
        .await
}

async fn bulk_staging_entry_void_core(
    state: &AppState,
    staging_entries: Vec<StagingEntry>,
    reason: Option<String>,
    modified_by: Option<String>,
) -> Vec<BulkOperationResultItem> {
    futures::stream::iter(staging_entries)
        .map(|staging_entry| {
            let reason = reason.clone();
            let modified_by = modified_by.clone();
            async move {
                let entity_id = staging_entry.id.clone();
                let logical_id = staging_entry.staging_entry_id.clone();

                match staging_entry::void_staging_entry_core(
                    state,
                    staging_entry,
                    reason,
                    modified_by,
                )
                .await
                {
                    Ok(Some(_)) => bulk_operation_utils::success_result_item(entity_id, logical_id),
                    Ok(None) => bulk_operation_utils::skipped_result_item(
                        entity_id,
                        "Staging entry not voidable".to_string(),
                        logical_id,
                    ),
                    Err(error) => bulk_operation_utils::failed_result_item(
                        entity_id,
                        error.current_context().to_string(),
                        Some(logical_id),
                    ),
                }
            }
        })
        .buffer_unordered(MAX_CONCURRENT_OPERATIONS)
        .collect::<Vec<_>>()
        .await
}

async fn bulk_transaction_void_core(
    state: &AppState,
    transactions: Vec<Transaction>,
    reason: Option<String>,
    modified_by: Option<String>,
) -> Vec<BulkOperationResultItem> {
    futures::stream::iter(transactions)
        .map(|transaction| {
            let reason = reason.clone();
            let modified_by = modified_by.clone();
            async move {
                let entity_id = transaction.id.clone();
                let logical_id = transaction.transaction_id.clone();

                match transaction::void_transaction_core(state, transaction, reason, modified_by)
                    .await
                {
                    Ok(Some(_)) => bulk_operation_utils::success_result_item(entity_id, logical_id),
                    Ok(None) => bulk_operation_utils::skipped_result_item(
                        entity_id,
                        "Transaction not voidable".to_string(),
                        logical_id,
                    ),
                    Err(error) => bulk_operation_utils::failed_result_item(
                        entity_id,
                        error.current_context().to_string(),
                        Some(logical_id),
                    ),
                }
            }
        })
        .buffer_unordered(MAX_CONCURRENT_OPERATIONS)
        .collect::<Vec<_>>()
        .await
}

async fn bulk_transaction_manual_post_core(
    state: &AppState,
    transactions: Vec<Transaction>,
    reason: Option<String>,
    modified_by: Option<String>,
) -> Vec<BulkOperationResultItem> {
    futures::stream::iter(transactions)
        .map(|transaction| {
            let reason = reason.clone();
            let modified_by = modified_by.clone();
            async move {
                let entity_id = transaction.id.clone();
                let logical_id = transaction.transaction_id.clone();

                match transaction::manual_post_transaction_core(
                    state,
                    transaction,
                    reason,
                    modified_by,
                )
                .await
                {
                    Ok(Some(_)) => bulk_operation_utils::success_result_item(entity_id, logical_id),
                    Ok(None) => bulk_operation_utils::skipped_result_item(
                        entity_id,
                        "Transaction not eligible for manual posting".to_string(),
                        logical_id,
                    ),
                    Err(error) => bulk_operation_utils::failed_result_item(
                        entity_id,
                        error.current_context().to_string(),
                        Some(logical_id),
                    ),
                }
            }
        })
        .buffer_unordered(MAX_CONCURRENT_OPERATIONS)
        .collect::<Vec<_>>()
        .await
}
