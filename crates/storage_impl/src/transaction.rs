use std::collections::HashMap;

use async_trait::async_trait;
use common_enums::{ExpectationStatus, Granularity, SearchDuplicateStatus};
use common_types::{
    date_time::{DefinedTimeRange, TimeRange},
    pagination::PaginationQuery,
    transaction::{TransactionAccountFilters, TransactionListFiltersV2, TransactionListSortField},
};
use diesel_models::{
    connection::WriteConnection,
    entry::{Entry, EntryNew, EntryUpdate},
    errors::DatabaseError,
    query::account_balance::AccountBalanceAccumulator,
    search_duplicate::{SearchDuplicate, SearchDuplicateUpdate},
    search_entry_key::SearchEntryKeyNew,
    search_expectation::{SearchExpectation, SearchExpectationNew, SearchExpectationUpdate},
    search_group::{SearchGroup, SearchGroupUpdate},
    transaction::{
        RuleAccountTransactionOverviewRow, Transaction, TransactionAccountView, TransactionNew,
        TransactionOverviewRow, TransactionRuleViewPage, TransactionTimeBucketRow,
        TransactionUpdate,
    },
    StorageResult,
};
use error_stack::ResultExt;
use futures::future;
use recon_env::logging;
use time::PrimitiveDateTime;

use crate::Store;

#[async_trait]
pub trait TransactionReadInterface {
    async fn find_by_id_and_profile(
        &self,
        id: &str,
        profile_id: &str,
    ) -> StorageResult<Transaction>;

    async fn find_transaction_by_transaction_id_and_version(
        &self,
        transaction_id: &str,
        version: i32,
    ) -> StorageResult<Transaction>;

    async fn find_latest_transaction_by_logical_id_and_profile_id(
        &self,
        transaction_id: &str,
        profile_id: &str,
    ) -> StorageResult<Option<Transaction>>;

    async fn list_by_transaction_id(
        &self,
        transaction_id: &str,
        limit: Option<i64>,
    ) -> StorageResult<Vec<Transaction>>;

    async fn list_transactions_by_primary_ids_and_profile(
        &self,
        transaction_ids: &[String],
        profile_id: &str,
        limit: Option<i64>,
    ) -> StorageResult<Vec<Transaction>>;

    async fn list_with_accounts_and_entries(
        &self,
        profile_id: &str,
        filters: TransactionAccountFilters,
        limit: Option<i64>,
    ) -> StorageResult<Vec<TransactionAccountView>>;

    async fn aggregate_transaction_status_counts_by_rule(
        &self,
        profile_id: &str,
        time_range: TimeRange,
        rule_missing_threshold_map: HashMap<String, Option<PrimitiveDateTime>>,
        rule_ids: Option<Vec<String>>,
    ) -> StorageResult<Vec<TransactionOverviewRow>>;

    async fn aggregate_transaction_status_counts_by_rule_and_account(
        &self,
        profile_id: &str,
        time_range: TimeRange,
        rule_missing_threshold_map: HashMap<String, Option<PrimitiveDateTime>>,
        rule_ids: Option<Vec<String>>,
    ) -> StorageResult<Vec<RuleAccountTransactionOverviewRow>>;

    async fn list_transactions_v2(
        &self,
        profile_id: &str,
        filter: TransactionListFiltersV2,
        rule_missing_threshold_map: HashMap<String, Option<PrimitiveDateTime>>,
        pagination: PaginationQuery<TransactionListSortField>,
    ) -> StorageResult<TransactionRuleViewPage>;

    async fn aggregate_transaction_time_series_by_rule(
        &self,
        profile_id: &str,
        time_range: DefinedTimeRange,
        granularity: Granularity,
        rule_missing_threshold_map: HashMap<String, Option<PrimitiveDateTime>>,
        rule_ids: Option<Vec<String>>,
    ) -> StorageResult<Vec<TransactionTimeBucketRow>>;
}

#[async_trait]
pub trait TransactionWriteInterface {
    async fn insert_transaction(&self, transaction: TransactionNew) -> StorageResult<Transaction>;

    async fn create_transaction_with_entries_and_expectations(
        &self,
        transaction: TransactionNew,
        entries: Vec<EntryNew>,
        search_expectations: Vec<SearchExpectationNew>,
        search_entry_keys: Vec<SearchEntryKeyNew>,
    ) -> StorageResult<(Transaction, Vec<Entry>, Vec<SearchExpectation>)>;

    /// Archives a transaction version with its entries, search duplicates, group and
    /// expectations, registering entry balance reversals in `balances`. Writes nothing
    /// to the account table: the caller owns the transaction and must flush `balances`
    /// before commit.
    async fn discard_transaction_with_entries_and_expectations_deferred(
        &self,
        conn: &impl WriteConnection,
        transaction: Transaction,
        balances: &mut AccountBalanceAccumulator,
    ) -> StorageResult<(
        Transaction,
        Vec<Entry>,
        Vec<SearchExpectation>,
        Option<SearchGroup>,
    )>;

    /// Same as the deferred variant, but atomic on its own: archives the transaction and
    /// everything linked to it in its own database transaction and applies the balance
    /// reversals before returning. Inside a caller's transaction this becomes a savepoint,
    /// so the archive commits or rolls back with the caller's other writes.
    async fn discard_transaction_with_entries_and_expectations(
        &self,
        conn: &impl WriteConnection,
        transaction: Transaction,
    ) -> StorageResult<(
        Transaction,
        Vec<Entry>,
        Vec<SearchExpectation>,
        Option<SearchGroup>,
    )>;
}

/// Any store that can hand out read connections can read transactions.
#[async_trait]
impl TransactionReadInterface for Store {
    async fn find_by_id_and_profile(
        &self,
        id: &str,
        profile_id: &str,
    ) -> StorageResult<Transaction> {
        let conn = self.read_conn().await?;
        Transaction::find_by_id_and_profile(&conn, id.to_string(), profile_id.to_string()).await
    }

    async fn find_transaction_by_transaction_id_and_version(
        &self,
        transaction_id: &str,
        version: i32,
    ) -> StorageResult<Transaction> {
        let conn = self.read_conn().await?;
        Transaction::find_by_transaction_id_and_version(&conn, transaction_id, version).await
    }

    async fn find_latest_transaction_by_logical_id_and_profile_id(
        &self,
        transaction_id: &str,
        profile_id: &str,
    ) -> StorageResult<Option<Transaction>> {
        let conn = self.read_conn().await?;
        Transaction::find_latest_version_by_logical_id_and_profile_id(
            &conn,
            transaction_id,
            profile_id,
        )
        .await
    }

    async fn list_by_transaction_id(
        &self,
        transaction_id: &str,
        limit: Option<i64>,
    ) -> StorageResult<Vec<Transaction>> {
        let conn = self.read_conn().await?;
        Transaction::list_by_transaction_id(&conn, transaction_id, limit).await
    }

    async fn list_transactions_by_primary_ids_and_profile(
        &self,
        primary_transaction_ids: &[String],
        profile_id: &str,
        limit: Option<i64>,
    ) -> StorageResult<Vec<Transaction>> {
        let conn = self.read_conn().await?;
        Transaction::list_transactions_by_primary_ids_and_profile(
            &conn,
            primary_transaction_ids,
            profile_id,
            limit,
        )
        .await
    }

    async fn list_with_accounts_and_entries(
        &self,
        profile_id: &str,
        filters: TransactionAccountFilters,
        limit: Option<i64>,
    ) -> StorageResult<Vec<TransactionAccountView>> {
        let conn = self.read_conn().await?;
        Transaction::list_with_accounts_and_entries(&conn, profile_id, filters, limit).await
    }

    async fn aggregate_transaction_status_counts_by_rule(
        &self,
        profile_id: &str,
        time_range: TimeRange,
        rule_missing_threshold_map: HashMap<String, Option<PrimitiveDateTime>>,
        rule_ids: Option<Vec<String>>,
    ) -> StorageResult<Vec<TransactionOverviewRow>> {
        let conn = self.read_conn().await?;
        Transaction::aggregate_status_counts_by_rule(
            &conn,
            profile_id,
            time_range,
            rule_missing_threshold_map,
            rule_ids,
        )
        .await
    }

    async fn aggregate_transaction_status_counts_by_rule_and_account(
        &self,
        profile_id: &str,
        time_range: TimeRange,
        rule_missing_threshold_map: HashMap<String, Option<PrimitiveDateTime>>,
        rule_ids: Option<Vec<String>>,
    ) -> StorageResult<Vec<RuleAccountTransactionOverviewRow>> {
        let conn = self.read_conn().await?;
        Transaction::aggregate_status_counts_by_rule_and_account(
            &conn,
            profile_id,
            time_range,
            rule_missing_threshold_map,
            rule_ids,
        )
        .await
    }

    async fn list_transactions_v2(
        &self,
        profile_id: &str,
        filter: TransactionListFiltersV2,
        rule_missing_threshold_map: HashMap<String, Option<PrimitiveDateTime>>,
        pagination: PaginationQuery<TransactionListSortField>,
    ) -> StorageResult<TransactionRuleViewPage> {
        let conn = self.read_conn().await?;
        Transaction::list_v2_paginated(
            &conn,
            profile_id,
            filter,
            rule_missing_threshold_map,
            pagination,
        )
        .await
    }

    async fn aggregate_transaction_time_series_by_rule(
        &self,
        profile_id: &str,
        time_range: DefinedTimeRange,
        granularity: Granularity,
        rule_missing_threshold_map: HashMap<String, Option<PrimitiveDateTime>>,
        rule_ids: Option<Vec<String>>,
    ) -> StorageResult<Vec<TransactionTimeBucketRow>> {
        let conn = self.read_conn().await?;
        Transaction::aggregate_time_series_status_counts_by_rule(
            &conn,
            profile_id,
            time_range,
            granularity,
            rule_missing_threshold_map,
            rule_ids,
        )
        .await
    }
}

/// Any store that can hand out write connections can write transactions.
#[async_trait]
impl TransactionWriteInterface for Store {
    async fn insert_transaction(&self, transaction: TransactionNew) -> StorageResult<Transaction> {
        let conn = self.write_conn().await?;
        transaction.insert(&conn).await
    }

    async fn create_transaction_with_entries_and_expectations(
        &self,
        transaction: TransactionNew,
        entries: Vec<EntryNew>,
        search_expectations: Vec<SearchExpectationNew>,
        search_entry_keys: Vec<SearchEntryKeyNew>,
    ) -> StorageResult<(Transaction, Vec<Entry>, Vec<SearchExpectation>)> {
        let conn = self.write_conn().await?;

        conn.transaction(|connection_pool| async move {
            // Insert all entries first
            let mut created_entries = Vec::new();
            for entry in entries {
                let created_entry = entry
                    .insert(&connection_pool)
                    .await
                    .map_err(|_| DatabaseError::Others)?;
                created_entries.push(created_entry);
            }

            SearchEntryKeyNew::batch_insert(search_entry_keys, &connection_pool)
                .await
                .map_err(|_| DatabaseError::Others)?;

            // Insert all search expectations
            let mut created_expectations = Vec::new();
            for expectation in search_expectations {
                let created_expectation = expectation
                    .insert(&connection_pool)
                    .await
                    .map_err(|_| DatabaseError::Others)?;
                created_expectations.push(created_expectation);
            }

            // Finally, insert the transaction
            let created_transaction = transaction
                .insert(&connection_pool)
                .await
                .map_err(|_| DatabaseError::Others)?;

            Ok::<_, DatabaseError>((created_transaction, created_entries, created_expectations))
        })
        .await
        .change_context(DatabaseError::Others)
        .attach("Failed to create transaction with entries and expectations atomically")
    }

    async fn discard_transaction_with_entries_and_expectations_deferred(
        &self,
        conn: &impl WriteConnection,
        transaction: Transaction,
        balances: &mut AccountBalanceAccumulator,
    ) -> StorageResult<(
        Transaction,
        Vec<Entry>,
        Vec<SearchExpectation>,
        Option<SearchGroup>,
    )> {
        // First, archive the existing transaction
        let archive_update = TransactionUpdate::DiscardUpdate {
            original_data: transaction.data.clone(),
        };
        Transaction::update_by_id(conn, &transaction.id, archive_update.into())
            .await
            .attach("Failed to archive old transaction")?;

        // Get entries for the existing transaction version
        let old_entries = Entry::list_by_transaction_id_and_version(
            conn,
            &transaction.transaction_id,
            Some(transaction.version),
        )
        .await
        .attach("Failed to fetch entries for transaction")?;

        // Archive the entries one by one. Their balance reversals are only registered
        // here; the single ordered account update happens when `balances` is flushed.
        for entry in &old_entries {
            Entry::discard_entry_by_id_deferred(
                conn,
                &entry.id,
                EntryUpdate::DiscardUpdate {
                    original_data: entry.data.clone(),
                }
                .into(),
                balances,
            )
            .await
            .attach_with(|| {
                format!(
                    "Failed to archive entry {} for transaction {}",
                    entry.id, transaction.transaction_id
                )
            })?;
        }

        // Archive search duplicates of the old entries
        future::try_join_all(old_entries.iter().filter_map(|entry| {
            entry
                .primary_staging_entry_id
                .as_ref()
                .map(|staging_entry_id| {
                    SearchDuplicate::update_by_primary_staging_entry_id(
                        conn,
                        staging_entry_id,
                        SearchDuplicateUpdate::StatusUpdate {
                            status: SearchDuplicateStatus::Archived,
                        }
                        .into(),
                    )
                })
        }))
        .await
        .attach("Failed to archive search duplicates for transaction")?;

        let search_group = SearchGroup::find_by_primary_transaction_id_and_profile_id(
            conn,
            &transaction.id,
            &transaction.profile_id,
        )
        .await
        .attach_with(|| {
            format!(
                "Failed to fetch search group for transaction {}",
                transaction.id
            )
        })?;

        if let Some(ref search_group) = search_group {
            SearchGroup::discard_by_id(
                conn,
                &search_group.id,
                SearchGroupUpdate::DiscardUpdate.into(),
            )
            .await
            .attach_with(|| {
                format!(
                    "Failed to archive search group {} for transaction {}",
                    search_group.id, transaction.id
                )
            })?;
        }

        // Archive search expectations for all entries
        let mut search_expectations = Vec::new();

        if !old_entries.is_empty() {
            search_expectations =
                SearchExpectation::batch_update_status_by_primary_transaction_ids(
                    conn,
                    vec![transaction.id.clone()],
                    SearchExpectationUpdate::StatusUpdate {
                        status: ExpectationStatus::Archived,
                    }
                    .into(),
                )
                .await
                .attach_with(|| {
                    format!(
                        "Failed to archive search expectations for transaction {}",
                        transaction.transaction_id
                    )
                })?;
        }

        Ok((transaction, old_entries, search_expectations, search_group))
    }

    async fn discard_transaction_with_entries_and_expectations(
        &self,
        conn: &impl WriteConnection,
        transaction: Transaction,
    ) -> StorageResult<(
        Transaction,
        Vec<Entry>,
        Vec<SearchExpectation>,
        Option<SearchGroup>,
    )> {
        // A savepoint if `conn` is already in a transaction, otherwise a new transaction.
        conn.transaction(|conn| async move {
            let mut balances = AccountBalanceAccumulator::new();

            let result = self
                .discard_transaction_with_entries_and_expectations_deferred(
                    &conn,
                    transaction,
                    &mut balances,
                )
                .await
                .map_err(|e| {
                    logging::error!("Failed to discard transaction: {:?}", e);
                    *e.current_context()
                })?;

            balances.flush(&conn).await.map_err(|e| {
                logging::error!(
                    "Failed to apply account balance reversals for discarded transaction: {:?}",
                    e
                );
                *e.current_context()
            })?;

            Ok::<_, DatabaseError>(result)
        })
        .await
        .change_context(DatabaseError::Others)
        .attach("Failed to discard transaction with entries and expectations atomically")
    }
}
