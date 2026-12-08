use api_models::{
    bulk_operations::{
        BulkOperationResultItem, StagingEntryBulkAction, StagingEntryBulkOperationRequest,
        StagingEntryBulkSelection, TransactionBulkAction, TransactionBulkOperationRequest,
        TransactionBulkSelection,
    },
    staging_entry::ApiListStagingEntriesFilters,
};
use common_enums::DieselStagingEntryStatus;
use common_types::{
    pagination::{CursorDirection, PaginationQuery, SortOrder},
    staging_entry::{
        ListStagingEntriesFilters, StagingEntryListFiltersV2, StagingEntryListSortField,
    },
    transformation::ListTransformationHistoryFilters,
};
use common_utils::{auth::AuthContext, date_time};
use diesel_models::{staging_entry::StagingEntry, transaction::Transaction};
use error_stack::{Report, ResultExt};
use futures::StreamExt;
use recon_env::logging;
use storage_impl::{
    transaction::TransactionReadInterface, transformation::TransformationHistoryReadInterface,
};
use tokio::sync::watch;

use std::collections::{hash_map::Entry, HashSet};
use std::ops::Not;

use crate::core::{staging_entry, transaction};
use crate::domain::staging_entry::{StagingEntryRetryJob, StagingEntryRetryJobs};
use crate::errors::bulk_operations::{BulkOperationError, BulkOperationResponse};
use crate::routes::AppState;
use crate::types::{
    transformers::{ForeignFrom, ForeignInto},
    ApplicationResponse,
};
use crate::utils::bulk_operations as bulk_operation_utils;

pub const MAX_BULK_RECORDS: usize = 500;
pub const MAX_CONCURRENT_OPERATIONS: usize = 10;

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
        StagingEntryBulkSelection::Filters { filters } => match request.action {
            StagingEntryBulkAction::Retry { reason } => {
                return trigger_staging_entry_retry(&state, filters, reason, auth_context).await;
            }
            StagingEntryBulkAction::Void { .. } => state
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
        },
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
        StagingEntryBulkAction::Retry { reason } => {
            bulk_staging_entry_retry_core(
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

async fn trigger_staging_entry_retry(
    state: &AppState,
    filters: ApiListStagingEntriesFilters,
    reason: Option<String>,
    auth_context: AuthContext,
) -> BulkOperationResponse<Vec<BulkOperationResultItem>> {
    let transformation_history_ids = match filters.ingestion_history_id {
        Some(ingestion_history_id) => Some(
            state
                .store
                .list_history_with_config_by_profile_id(
                    &auth_context.profile_id,
                    ListTransformationHistoryFilters {
                        transformation_id: None,
                        ingestion_history_id: Some(ingestion_history_id),
                        account_id: None,
                        status: None,
                        time_range: None,
                    },
                )
                .await
                .change_context(BulkOperationError::InternalServerError)?
                .into_iter()
                .map(|view| view.history.id)
                .collect(),
        ),
        None => None,
    };

    let filters = StagingEntryListFiltersV2 {
        status: Some(vec![
            DieselStagingEntryStatus::NeedsManualReviewNoExpectationEntryFound,
        ]),
        entry_type: filters.entry_type,
        account_ids: filters.account_id.map(|account_id| vec![account_id]),
        transformation_config_ids: None,
        transformation_history_id: filters.transformation_history_id,
        transformation_history_ids,
        currency: filters.currency,
        time_range: filters.time_range,
        staging_entry_id: filters.staging_entry_id,
        order_id: None,
    };

    let count = state
        .store
        .count_staging_entries_by_profile_and_filters(
            &auth_context.profile_id,
            filters.clone(),
            None,
        )
        .await
        .change_context(BulkOperationError::InternalServerError)?;
    let total_entries =
        u64::try_from(count).change_context(BulkOperationError::InternalServerError)?;

    let retry_job = StagingEntryRetryJob {
        filters,
        reason,
        modified_by: auth_context.user_id,
        total_entries,
        created_at: date_time::now(),
    };

    let is_queued = state
        .staging_entry_retry_jobs
        .send_if_modified(
            |retry_jobs| match retry_jobs.entry(auth_context.profile_id.clone()) {
                Entry::Occupied(_) => false,
                Entry::Vacant(vacant_entry) => {
                    vacant_entry.insert(retry_job);
                    true
                }
            },
        );

    if !is_queued {
        return Err(Report::new(BulkOperationError::RetryAlreadyInProgress));
    }

    Ok(ApplicationResponse::json(Vec::new()))
}

pub async fn staging_entry_retry_processor(
    state: AppState,
    mut retry_jobs: watch::Receiver<StagingEntryRetryJobs>,
) {
    logging::info!("Staging entry retry processor task started");

    loop {
        let queued_job = retry_jobs
            .borrow_and_update()
            .iter()
            .next()
            .map(|(profile_id, retry_job)| (profile_id.clone(), retry_job.clone()));

        match queued_job {
            Some((profile_id, retry_job)) => {
                run_staging_entry_retry_job(&state, &profile_id, retry_job).await;
            }
            None => {
                if retry_jobs.changed().await.is_err() {
                    logging::error!("Staging entry retry channel closed, exiting");
                    break;
                }
            }
        }
    }

    logging::info!("Staging entry retry processor task exiting");
}

async fn run_staging_entry_retry_job(
    state: &AppState,
    profile_id: &str,
    retry_job: StagingEntryRetryJob,
) {
    const BATCH_SIZE: u16 = 1;

    logging::info!("Staging entry retry started for profile {}", profile_id);

    let mut cursor_id = None;

    loop {
        match state
            .store
            .list_staging_entries_v2(
                profile_id,
                retry_job.filters.clone(),
                PaginationQuery {
                    direction: CursorDirection::Next,
                    sort_by: StagingEntryListSortField::Id { id: cursor_id },
                    order: SortOrder::Asc,
                    fetch_limit: BATCH_SIZE,
                },
            )
            .await
        {
            Ok(page) => {
                cursor_id = page.views.last().map(|view| view.staging_entry.id.clone());

                // Versions created after the job was queued were already retried and failed again
                for staging_entry in page
                    .views
                    .into_iter()
                    .map(|view| view.staging_entry)
                    .filter(|staging_entry| staging_entry.created_at < retry_job.created_at)
                {
                    logging::info!("Retrying staging entry {}", staging_entry.id);

                    if let Err(error) = staging_entry::retry_staging_entry_core(
                        state,
                        staging_entry,
                        retry_job.reason.clone(),
                        retry_job.modified_by.clone(),
                    )
                    .await
                    {
                        logging::error!("Failed to retry staging entry: {:?}", error);
                    }
                }

                if !page.has_more {
                    break;
                }
            }
            Err(error) => {
                logging::error!(
                    "Failed to list staging entries to retry for profile {}: {:?}",
                    profile_id,
                    error
                );
                break;
            }
        }
    }

    state.staging_entry_retry_jobs.send_modify(|retry_jobs| {
        retry_jobs.remove(profile_id);
    });

    logging::info!("Staging entry retry finished for profile {}", profile_id);
}

async fn bulk_staging_entry_retry_core(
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

                match staging_entry::retry_staging_entry_core(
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
                        "Staging entry not retryable".to_string(),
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
