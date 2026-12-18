use async_bb8_diesel::AsyncRunQueryDsl;
use common_utils::{chunking::chunked, date_time};
use diesel::{debug_query, pg::Pg, prelude::*};
use error_stack::ResultExt;
use futures::future;
use recon_env::logging;

use crate::{
    connection::{ReadConnection, WriteConnection},
    entry::{Entry, EntryNew, EntryPage, EntryUpdateInternal, ExpectedEntryUpdateInternal},
    errors::DatabaseError,
    query::generics,
    schema::{
        account,
        entry::{self, dsl},
    },
    search_duplicate::{SearchDuplicate, SearchDuplicateUpdate},
    StorageResult,
};

use common_enums::{
    BalanceDirection, DieselEntryLinkingStatus, EntryStatus, SearchDuplicateStatus,
};
use common_types::{
    entry::{EntryListFilters, EntryListSortField, ListEntriesFilters},
    pagination::{CursorDirection, PaginationQuery},
    units::MinorUnit,
};

const ENTRY_BATCH_CHUNK_SIZE: usize = 1000;

/// Represents balance changes for an account
#[derive(Debug, Clone, PartialEq)]
pub struct BalanceDelta {
    pub pending_credits: i64,
    pub pending_debits: i64,
    pub matched_credits: i64,
    pub matched_debits: i64,
    pub expected_credits: i64,
    pub expected_debits: i64,
    pub mismatched_credits: i64,
    pub mismatched_debits: i64,
    pub posted_credits: i64,
    pub posted_debits: i64,
}

impl BalanceDelta {
    fn plus(self, other: Self) -> Self {
        Self {
            pending_credits: self.pending_credits + other.pending_credits,
            pending_debits: self.pending_debits + other.pending_debits,
            matched_credits: self.matched_credits + other.matched_credits,
            matched_debits: self.matched_debits + other.matched_debits,
            expected_credits: self.expected_credits + other.expected_credits,
            expected_debits: self.expected_debits + other.expected_debits,
            mismatched_credits: self.mismatched_credits + other.mismatched_credits,
            mismatched_debits: self.mismatched_debits + other.mismatched_debits,
            posted_credits: self.posted_credits + other.posted_credits,
            posted_debits: self.posted_debits + other.posted_debits,
        }
    }

    pub fn negative(self) -> Self {
        Self {
            pending_credits: -self.pending_credits,
            pending_debits: -self.pending_debits,
            matched_credits: -self.matched_credits,
            matched_debits: -self.matched_debits,
            expected_credits: -self.expected_credits,
            expected_debits: -self.expected_debits,
            mismatched_credits: -self.mismatched_credits,
            mismatched_debits: -self.mismatched_debits,
            posted_credits: -self.posted_credits,
            posted_debits: -self.posted_debits,
        }
    }
}

/// Enum representing different balance update intentions
#[derive(Debug, Clone)]
pub enum BalanceEffect {
    ApplyEntry {
        entry_type: BalanceDirection,
        status: EntryStatus,
        amount: MinorUnit,
    },
    ArchiveEntry {
        entry_type: BalanceDirection,
        original_status: EntryStatus,
        amount: MinorUnit,
    },
}

/// Calculate balance deltas for a given entry status and type
pub fn calculate_balance_deltas(
    amount: i64,
    entry_type: BalanceDirection,
    status: EntryStatus,
) -> BalanceDelta {
    match (status, entry_type) {
        // Posted entries only affect posted balances
        (EntryStatus::Posted, BalanceDirection::Credit) => BalanceDelta {
            pending_credits: 0,
            pending_debits: 0,
            matched_credits: 0,
            matched_debits: 0,
            expected_credits: 0,
            expected_debits: 0,
            mismatched_credits: 0,
            mismatched_debits: 0,
            posted_credits: amount,
            posted_debits: 0,
        },
        (EntryStatus::Posted, BalanceDirection::Debit) => BalanceDelta {
            pending_credits: 0,
            pending_debits: 0,
            matched_credits: 0,
            matched_debits: 0,
            expected_credits: 0,
            expected_debits: 0,
            mismatched_credits: 0,
            mismatched_debits: 0,
            posted_credits: 0,
            posted_debits: amount,
        },
        // Pending entries only affect pending balances
        (EntryStatus::Pending, BalanceDirection::Credit) => BalanceDelta {
            pending_credits: amount,
            pending_debits: 0,
            matched_credits: 0,
            matched_debits: 0,
            expected_credits: 0,
            expected_debits: 0,
            mismatched_credits: 0,
            mismatched_debits: 0,
            posted_credits: 0,
            posted_debits: 0,
        },
        (EntryStatus::Pending, BalanceDirection::Debit) => BalanceDelta {
            pending_credits: 0,
            pending_debits: amount,
            matched_credits: 0,
            matched_debits: 0,
            expected_credits: 0,
            expected_debits: 0,
            mismatched_credits: 0,
            mismatched_debits: 0,
            posted_credits: 0,
            posted_debits: 0,
        },
        // Expected entries only affect expected balances
        (EntryStatus::Expected, BalanceDirection::Credit) => BalanceDelta {
            pending_credits: 0,
            pending_debits: 0,
            matched_credits: 0,
            matched_debits: 0,
            expected_credits: amount,
            expected_debits: 0,
            mismatched_credits: 0,
            mismatched_debits: 0,
            posted_credits: 0,
            posted_debits: 0,
        },
        (EntryStatus::Expected, BalanceDirection::Debit) => BalanceDelta {
            pending_credits: 0,
            pending_debits: 0,
            matched_credits: 0,
            matched_debits: 0,
            expected_credits: 0,
            expected_debits: amount,
            mismatched_credits: 0,
            mismatched_debits: 0,
            posted_credits: 0,
            posted_debits: 0,
        },
        // Mismatched entries only affect mismatched balances
        (EntryStatus::Mismatched, BalanceDirection::Credit) => BalanceDelta {
            pending_credits: 0,
            pending_debits: 0,
            matched_credits: 0,
            matched_debits: 0,
            expected_credits: 0,
            expected_debits: 0,
            mismatched_credits: amount,
            mismatched_debits: 0,
            posted_credits: 0,
            posted_debits: 0,
        },
        (EntryStatus::Mismatched, BalanceDirection::Debit) => BalanceDelta {
            pending_credits: 0,
            pending_debits: 0,
            matched_credits: 0,
            matched_debits: 0,
            expected_credits: 0,
            expected_debits: 0,
            mismatched_credits: 0,
            mismatched_debits: amount,
            posted_credits: 0,
            posted_debits: 0,
        },
        // Archived entries don't affect any balance
        (EntryStatus::Archived, _) => BalanceDelta {
            pending_credits: 0,
            pending_debits: 0,
            matched_credits: 0,
            matched_debits: 0,
            expected_credits: 0,
            expected_debits: 0,
            mismatched_credits: 0,
            mismatched_debits: 0,
            posted_credits: 0,
            posted_debits: 0,
        },
        (EntryStatus::Void, _) => BalanceDelta {
            pending_credits: 0,
            pending_debits: 0,
            matched_credits: 0,
            matched_debits: 0,
            expected_credits: 0,
            expected_debits: 0,
            mismatched_credits: 0,
            mismatched_debits: 0,
            posted_credits: 0,
            posted_debits: 0,
        },
        (EntryStatus::Matched, BalanceDirection::Credit) => BalanceDelta {
            pending_credits: 0,
            pending_debits: 0,
            matched_credits: amount,
            matched_debits: 0,
            expected_credits: 0,
            expected_debits: 0,
            mismatched_credits: 0,
            mismatched_debits: 0,
            posted_credits: 0,
            posted_debits: 0,
        },
        (EntryStatus::Matched, BalanceDirection::Debit) => BalanceDelta {
            pending_credits: 0,
            pending_debits: 0,
            matched_credits: 0,
            matched_debits: amount,
            expected_credits: 0,
            expected_debits: 0,
            mismatched_credits: 0,
            mismatched_debits: 0,
            posted_credits: 0,
            posted_debits: 0,
        },
    }
}

/// Unified function to update account balance based on the specified effect
async fn update_account_balance(
    conn: &impl WriteConnection,
    account_id: &str,
    effect: BalanceEffect,
) -> StorageResult<()> {
    apply_balance_delta(conn, account_id, balance_delta_of(effect)).await
}

/// One balance update per account for a set of entries. The totals are the same as one update per
/// entry; repeated updates of one account row inside a transaction get slower with every update.
pub async fn apply_balance_effects(
    conn: &impl WriteConnection,
    effects: impl IntoIterator<Item = (String, BalanceEffect)>,
) -> StorageResult<()> {
    let mut delta_per_account: std::collections::BTreeMap<String, BalanceDelta> =
        std::collections::BTreeMap::new();
    for (account_id, effect) in effects {
        let delta = balance_delta_of(effect);
        let total = match delta_per_account.remove(&account_id) {
            Some(total) => total.plus(delta),
            None => delta,
        };
        delta_per_account.insert(account_id, total);
    }
    for (account_id, delta) in delta_per_account {
        apply_balance_delta(conn, &account_id, delta).await?;
    }
    Ok(())
}

fn balance_delta_of(effect: BalanceEffect) -> BalanceDelta {
    match effect {
        BalanceEffect::ApplyEntry {
            entry_type,
            status,
            amount,
        } => {
            let amount_i64 = amount.get_amount_as_i64();
            calculate_balance_deltas(amount_i64, entry_type, status)
        }
        BalanceEffect::ArchiveEntry {
            entry_type,
            original_status,
            amount,
        } => {
            let amount_i64 = amount.get_amount_as_i64();
            calculate_balance_deltas(amount_i64, entry_type, original_status).negative()
        }
    }
}

/// Balance deltas of one database transaction per account, written once before it commits.
#[derive(Default)]
pub struct PendingBalances(std::sync::Mutex<std::collections::BTreeMap<String, BalanceDelta>>);

impl PendingBalances {
    fn add(&self, account_id: &str, delta: BalanceDelta) {
        let mut deltas = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let total = match deltas.remove(account_id) {
            Some(total) => total.plus(delta),
            None => delta,
        };
        deltas.insert(account_id.to_owned(), total);
    }

    fn take(&self) -> std::collections::BTreeMap<String, BalanceDelta> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
    }
}

/// Accounts in id order, the same order for every transaction, so two transactions never wait on
/// each other's account rows in opposite orders.
pub(crate) async fn write_pending_balances(
    conn: &crate::PgPooledConn,
    pending: &PendingBalances,
) -> Result<(), diesel::result::Error> {
    for (account_id, deltas) in pending.take() {
        update_account_row(conn, &account_id, deltas).await?;
    }
    Ok(())
}

async fn apply_balance_delta(
    conn: &impl WriteConnection,
    account_id: &str,
    deltas: BalanceDelta,
) -> StorageResult<()> {
    if let Some(pending) = conn.pending_balances() {
        pending.add(account_id, deltas);
        return Ok(());
    }
    generics::db_metrics::track_database_call::<account::table, _, _>(
        update_account_row(conn.inner(), account_id, deltas),
        generics::db_metrics::DatabaseOperation::Update,
    )
    .await
    .change_context(DatabaseError::Others)
    .attach("Error updating account balances")?;

    Ok(())
}

async fn update_account_row(
    conn: &crate::PgPooledConn,
    account_id: &str,
    deltas: BalanceDelta,
) -> Result<usize, diesel::result::Error> {
    let account_filter = account::table.filter(account::dsl::id.eq(account_id.to_owned()));
    diesel::update(account_filter)
            .set((
                account::dsl::pending_credits
                    .eq(account::dsl::pending_credits + deltas.pending_credits),
                account::dsl::pending_debits
                    .eq(account::dsl::pending_debits + deltas.pending_debits),
                account::dsl::posted_credits
                    .eq(account::dsl::posted_credits + deltas.posted_credits),
                account::dsl::posted_debits.eq(account::dsl::posted_debits + deltas.posted_debits),
                account::dsl::expected_credits
                    .eq(account::dsl::expected_credits + deltas.expected_credits),
                account::dsl::expected_debits
                    .eq(account::dsl::expected_debits + deltas.expected_debits),
                account::dsl::mismatched_credits
                    .eq(account::dsl::mismatched_credits + deltas.mismatched_credits),
                account::dsl::mismatched_debits
                    .eq(account::dsl::mismatched_debits + deltas.mismatched_debits),
                account::dsl::matched_credits
                    .eq(account::dsl::matched_credits + deltas.matched_credits),
                account::dsl::matched_debits
                    .eq(account::dsl::matched_debits + deltas.matched_debits),
                account::dsl::last_modified_at.eq(date_time::now()),
            ))
            .execute_async(conn)
            .await
}

impl EntryNew {
    pub async fn insert(self, conn: &impl WriteConnection) -> StorageResult<Entry> {
        let account_id = self.account_id.clone();
        let amount = self.amount;
        let entry_type = self.balance_direction;
        let status = self.status;

        conn.transaction(|conn| async move {
            // First, insert the entry
            let inserted_entry: Entry =
                generics::generic_insert(&conn, self).await.map_err(|e| {
                    logging::error!("Error inserting entry: {:?}", e);
                    *e.current_context()
                })?;

            // Update account balance
            update_account_balance(
                &conn,
                &account_id,
                BalanceEffect::ApplyEntry {
                    entry_type,
                    status,
                    amount,
                },
            )
            .await
            .map_err(|e| {
                logging::error!("Error updating account balance for new entry: {:?}", e);
                *e.current_context()
            })?;

            if let Some(staging_entry_id) = inserted_entry.primary_staging_entry_id.clone() {
                let status = match inserted_entry.status {
                    EntryStatus::Void | EntryStatus::Archived => SearchDuplicateStatus::Archived,
                    EntryStatus::Expected
                    | EntryStatus::Posted
                    | EntryStatus::Matched
                    | EntryStatus::Mismatched
                    | EntryStatus::Pending => SearchDuplicateStatus::Active,
                };

                SearchDuplicate::update_by_primary_staging_entry_id(
                    &conn,
                    &staging_entry_id,
                    SearchDuplicateUpdate::StatusUpdate { status }.into(),
                )
                .await
                .map_err(|e| {
                    logging::error!(
                        "Error updating search duplicate status for new entry: {:?}",
                        e
                    );
                    *e.current_context()
                })?;
            }

            Result::<_, DatabaseError>::Ok(inserted_entry)
        })
        .await
        .change_context(DatabaseError::Others)
        .attach("Transaction failed while inserting entry and updating account balance")
    }

    pub async fn batch_insert_chunked(
        conn: &impl WriteConnection,
        entries: Vec<Self>,
    ) -> StorageResult<Vec<Entry>> {
        if entries.is_empty() {
            return Ok(Vec::new());
        }

        let entry_count = entries.len();

        conn.transaction(|conn| async move {
            let mut inserted_entries: Vec<Entry> = Vec::with_capacity(entry_count);

            for (chunk_idx, chunk) in chunked(entries.clone(), ENTRY_BATCH_CHUNK_SIZE).enumerate() {
                let chunk_len = chunk.len();
                let query = diesel::insert_into(entry::table).values(chunk);
                logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

                let rows: Vec<Entry> =
                    generics::db_metrics::track_database_call::<entry::table, _, _>(
                        query
                            .get_results_async(conn.inner()),
                        generics::db_metrics::DatabaseOperation::Insert,
                    )
                    .await
                    .map_err(|e| {
                        logging::error!(
                            "Error while inserting entry chunk (chunk_idx={chunk_idx}, chunk_len={chunk_len}, total={entry_count}): {e:?}",
                        );
                        DatabaseError::Others
                    })?;

                inserted_entries.extend(rows);
            }

            apply_balance_effects(
                &conn,
                entries.iter().map(|entry| {
                    (
                        entry.account_id.clone(),
                        BalanceEffect::ApplyEntry {
                            entry_type: entry.balance_direction,
                            status: entry.status,
                            amount: entry.amount,
                        },
                    )
                }),
            )
            .await
            .map_err(|e| {
                logging::error!("Error updating account balances for batch insert: {:?}", e);
                *e.current_context()
            })?;

            // Reactivate search duplicates, one statement per resulting status
            let mut ids_per_status: Vec<(SearchDuplicateStatus, Vec<String>)> = Vec::new();
            for entry in &entries {
                let Some(staging_entry_id) = entry.primary_staging_entry_id.clone() else {
                    continue;
                };
                let status = match entry.status {
                    EntryStatus::Void | EntryStatus::Archived => SearchDuplicateStatus::Archived,
                    EntryStatus::Expected | EntryStatus::Posted | EntryStatus::Matched | EntryStatus::Mismatched | EntryStatus::Pending => SearchDuplicateStatus::Active
                };
                match ids_per_status.iter_mut().find(|(known, _)| *known == status) {
                    Some((_, ids)) => ids.push(staging_entry_id),
                    None => ids_per_status.push((status, vec![staging_entry_id])),
                }
            }
            for (status, ids) in ids_per_status {
                SearchDuplicate::set_status_by_primary_staging_entry_ids(&conn, ids, status)
                    .await
                    .map_err(|e| {
                        logging::error!("Error updating search duplicates for batch insert: {:?}", e);
                        *e.current_context()
                    })?;
            }

            Result::<_, DatabaseError>::Ok(inserted_entries)
        })
        .await
        .change_context(DatabaseError::Others)
        .attach_with(move || {
            format!("Transaction failed while batch inserting {entry_count} entries and updating account balances")
        })
    }
}

impl Entry {
    /// Archives entries the way `discard_entry_by_id` does, with one UPDATE per original status
    /// and one balance update per account instead of a savepoint, an UPDATE and a balance update
    /// per entry. Every entry must still be live, as before.
    pub async fn discard_entries(
        conn: &impl WriteConnection,
        entries: &[Self],
    ) -> StorageResult<Vec<Self>> {
        let now = date_time::now();
        let mut ids_per_status: Vec<(EntryStatus, Vec<String>)> = Vec::new();
        for entry in entries {
            let original_status: EntryStatus = (&entry.data).into();
            match ids_per_status.iter_mut().find(|(known, _)| *known == original_status) {
                Some((_, ids)) => ids.push(entry.id.clone()),
                None => ids_per_status.push((original_status, vec![entry.id.clone()])),
            }
        }

        let mut discarded: Vec<Self> = Vec::with_capacity(entries.len());
        for (original_status, ids) in ids_per_status {
            let rows: Vec<Self> = diesel::update(
                dsl::entry
                    .filter(dsl::id.eq_any(ids))
                    .filter(dsl::status.ne(EntryStatus::Archived)),
            )
            .set((
                dsl::status.eq(EntryStatus::Archived),
                dsl::data.eq(common_types::entry::EntryData::V2(
                    common_types::entry::EntryDataV2::Archived,
                )),
                dsl::discarded_at.eq(Some(now)),
                dsl::discarded_status.eq(Some(original_status)),
                dsl::discarded_data.eq(dsl::data.nullable()),
                dsl::last_modified_at.eq(now),
            ))
            .get_results_async(conn.inner())
            .await
            .change_context(DatabaseError::Others)
            .attach("Error while archiving entries")?;
            discarded.extend(rows);
        }

        if discarded.len() != entries.len() {
            return Err(error_stack::Report::new(DatabaseError::NotFound).attach(format!(
                "Expected to archive {} entries, archived {}",
                entries.len(),
                discarded.len()
            )));
        }

        apply_balance_effects(
            conn,
            discarded.iter().filter_map(|entry| {
                entry.discarded_status.map(|original_status| {
                    (
                        entry.account_id.clone(),
                        BalanceEffect::ArchiveEntry {
                            entry_type: entry.balance_direction,
                            original_status,
                            amount: entry.amount,
                        },
                    )
                })
            }),
        )
        .await?;

        Ok(discarded)
    }

    pub async fn update_by_id(
        conn: &impl WriteConnection,
        entry_id: &str,
        entry_update: EntryUpdateInternal,
    ) -> StorageResult<Self> {
        generics::generic_update_with_unique_predicate_get_result::<entry::table, _, _, _>(
            conn,
            dsl::id.eq(entry_id.to_owned()),
            entry_update,
        )
        .await
        .attach_with(|| format!("Error while updating entry for entry_id: {entry_id}"))
    }

    pub async fn find_by_entry_id(
        conn: &impl ReadConnection,
        entry_id: String,
    ) -> StorageResult<Self> {
        generics::generic_find_by_id::<entry::table, _, _>(conn, entry_id).await
    }

    pub async fn list_by_account_id(
        conn: &impl ReadConnection,
        account_id: &str,
        filters: ListEntriesFilters,
    ) -> StorageResult<Vec<Self>> {
        let mut query = dsl::entry
            .filter(dsl::account_id.eq(account_id.to_owned()))
            .into_boxed();

        if let Some(status) = filters.status {
            query = query.filter(dsl::status.eq_any(status));
        }

        if let Some(entry_type) = filters.entry_type {
            query = query.filter(dsl::balance_direction.eq_any(entry_type));
        }

        if let Some(time_range) = filters.time_range {
            query = query.filter(dsl::effective_at.ge(time_range.start_time));

            if let Some(end_time) = time_range.end_time {
                query = query.filter(dsl::effective_at.le(end_time));
            }
        }

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        match generics::db_metrics::track_database_call::<entry::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        {
            Ok(value) => Ok(value),
            Err(err) => match err {
                diesel::result::Error::NotFound => {
                    Err(error_stack::Report::new(err)).change_context(DatabaseError::NotFound)
                }
                _ => Err(error_stack::Report::new(err)).change_context(DatabaseError::Others),
            },
        }
        .attach_with(|| format!("Error while listing entries for account_id: {account_id}"))
    }

    pub async fn list_by_transaction_id_and_version(
        conn: &impl ReadConnection,
        transaction_id: &str,
        version: Option<i32>,
    ) -> StorageResult<Vec<Self>> {
        let mut query = dsl::entry
            .filter(dsl::logical_transaction_id.eq(transaction_id.to_owned()))
            .into_boxed();

        if let Some(version) = version {
            query = query.filter(dsl::transaction_version.eq(version));
        }

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        match generics::db_metrics::track_database_call::<entry::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        {
            Ok(value) => Ok(value),
            Err(err) => match err {
                diesel::result::Error::NotFound => {
                    Err(error_stack::Report::new(err)).change_context(DatabaseError::NotFound)
                }
                _ => Err(error_stack::Report::new(err)).change_context(DatabaseError::Others),
            },
        }
        .attach_with(|| format!("Error while listing entries for transaction_id: {transaction_id}"))
    }

    pub async fn list_paginated(
        conn: &impl ReadConnection,
        filters: EntryListFilters,
        pagination: PaginationQuery<EntryListSortField>,
    ) -> StorageResult<EntryPage> {
        let logical_transaction_id = filters.logical_transaction_id;

        let mut query = dsl::entry
            .filter(dsl::logical_transaction_id.eq(logical_transaction_id.clone()))
            .filter(dsl::transaction_version.eq(filters.version))
            .into_boxed();

        if let Some(account_ids) = filters.account_ids {
            query = query.filter(dsl::account_id.eq_any(account_ids));
        }

        if let Some(entry_type) = filters.entry_type {
            query = query.filter(dsl::balance_direction.eq(entry_type));
        }

        if let Some(currency) = filters.currency {
            query = query.filter(dsl::currency.eq_any(currency));
        }

        if let Some(status) = filters.status {
            query = query.filter(dsl::status.eq_any(status));
        }

        if let Some(time_range) = filters.time_range {
            query = query.filter(dsl::effective_at.ge(time_range.start_time));

            if let Some(end_time) = time_range.end_time {
                query = query.filter(dsl::effective_at.le(end_time));
            }
        }

        if let Some(staging_entry_ids) = filters.staging_entry_ids {
            query = query.filter(dsl::primary_staging_entry_id.eq_any(staging_entry_ids));
        }

        if let Some(transformation_config_ids) = filters.transformation_config_ids {
            query = query.filter(dsl::transformation_config_id.eq_any(transformation_config_ids));
        }

        if let Some(order_ids) = filters.order_ids {
            query = query.filter(dsl::entry_identifier.eq_any(order_ids));
        }

        let ascending = pagination.ascending();

        query = match &pagination.sort_by {
            EntryListSortField::Id { id } => {
                if let Some(cursor_id) = id {
                    query = if ascending {
                        query.filter(dsl::id.gt(cursor_id.clone()))
                    } else {
                        query.filter(dsl::id.lt(cursor_id.clone()))
                    };
                }

                if ascending {
                    query.order(dsl::id.asc())
                } else {
                    query.order(dsl::id.desc())
                }
            }
            EntryListSortField::EffectiveAt { cursor_value } => {
                if let Some(cursor) = cursor_value {
                    query = if ascending {
                        query.filter(
                            dsl::effective_at
                                .gt(cursor.effective_at)
                                .or(dsl::effective_at
                                    .eq(cursor.effective_at)
                                    .and(dsl::id.gt(cursor.id.clone()))),
                        )
                    } else {
                        query.filter(
                            dsl::effective_at
                                .lt(cursor.effective_at)
                                .or(dsl::effective_at
                                    .eq(cursor.effective_at)
                                    .and(dsl::id.lt(cursor.id.clone()))),
                        )
                    };
                }

                if ascending {
                    query.order((dsl::effective_at.asc(), dsl::id.asc()))
                } else {
                    query.order((dsl::effective_at.desc(), dsl::id.desc()))
                }
            }
        };

        query = query.limit(i64::from(pagination.fetch_limit + 1));

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        let mut entries: Vec<Self> =
            generics::db_metrics::track_database_call::<entry::table, _, _>(
                query.get_results_async(conn.inner()),
                generics::db_metrics::DatabaseOperation::Filter,
            )
            .await
            .change_context(DatabaseError::Others)
            .attach_with(|| {
                format!(
                    "Error while listing entries for logical_transaction_id: {logical_transaction_id}"
                )
            })?;

        let request_limit = usize::from(pagination.fetch_limit);
        let has_more = entries.len() > request_limit;
        if has_more {
            entries.truncate(request_limit);
        }

        if matches!(pagination.direction, CursorDirection::Previous) {
            entries.reverse();
        }

        Ok(EntryPage { entries, has_more })
    }

    pub async fn list_expected_by_transaction_id_version_and_account(
        conn: &impl ReadConnection,
        transaction_id: &str,
        version: i32,
        account_id: &str,
    ) -> StorageResult<Vec<Self>> {
        let query = dsl::entry
            .filter(dsl::logical_transaction_id.eq(transaction_id.to_owned()))
            .filter(dsl::transaction_version.eq(version))
            .filter(dsl::account_id.eq(account_id.to_owned()))
            .filter(dsl::status.eq(EntryStatus::Expected));

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!(
                "Error while listing expected entries for transaction_id: {transaction_id}, version: {version}, account_id: {account_id}"
            )
        })
    }

    pub async fn find_first_pending_source_by_transaction_id_and_version(
        conn: &impl ReadConnection,
        transaction_id: &str,
        version: i32,
        source_account_id: &str,
    ) -> StorageResult<Self> {
        let query = dsl::entry
            .filter(dsl::logical_transaction_id.eq(transaction_id.to_owned()))
            .filter(dsl::transaction_version.eq(version))
            .filter(dsl::account_id.eq(source_account_id.to_owned()))
            .filter(dsl::status.eq(EntryStatus::Pending))
            .order((dsl::effective_at.asc(), dsl::id.asc()))
            .limit(1);

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        let result: Self = generics::db_metrics::track_database_call::<entry::table, _, _>(
            query.get_result_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!(
                "Error while finding first pending source entry for transaction_id: {transaction_id}, version: {version}, source_account_id: {source_account_id}",
            )
        })?;

        Ok(result)
    }

    pub async fn update_expected_for_source_append(
        conn: &impl WriteConnection,
        current: &Self,
        update: ExpectedEntryUpdateInternal,
    ) -> StorageResult<Self> {
        update_account_balance(
            conn,
            &current.account_id,
            BalanceEffect::ArchiveEntry {
                entry_type: current.balance_direction,
                original_status: EntryStatus::Expected,
                amount: current.amount,
            },
        )
        .await?;

        let updated =
            generics::generic_update_with_unique_predicate_get_result::<entry::table, _, _, Self>(
                conn,
                dsl::id
                    .eq(current.id.clone())
                    .and(dsl::status.eq(EntryStatus::Expected)),
                update,
            )
            .await
            .attach_with(|| {
                format!(
                    "Error while updating expected entry after source append: {}",
                    current.id
                )
            })?;

        update_account_balance(
            conn,
            &updated.account_id,
            BalanceEffect::ApplyEntry {
                entry_type: updated.balance_direction,
                status: EntryStatus::Expected,
                amount: updated.amount,
            },
        )
        .await?;

        Ok(updated)
    }

    pub async fn discard_entry_by_id(
        conn: &impl WriteConnection,
        entry_id: &str,
        entry_update: EntryUpdateInternal,
    ) -> StorageResult<Self> {
        conn.transaction(|conn| async move {
            let updated_entry = generics::generic_update_with_unique_predicate_get_result::<
                entry::table,
                _,
                _,
                Self,
            >(
                &conn,
                dsl::id
                    .eq(entry_id.to_owned())
                    .and(dsl::status.ne(EntryStatus::Archived)),
                entry_update,
            )
            .await
            .map_err(|e| {
                logging::error!(
                    "Error while discarding entry for entry_id: {}: {:?}",
                    entry_id,
                    e
                );
                *e.current_context()
            })?;

            if let Some(original_status) = updated_entry.discarded_status {
                update_account_balance(
                    &conn,
                    &updated_entry.account_id,
                    BalanceEffect::ArchiveEntry {
                        entry_type: updated_entry.balance_direction,
                        original_status,
                        amount: updated_entry.amount,
                    },
                )
                .await
                .map_err(|e| {
                    logging::error!(
                        "Error updating account balance for entry_id: {}: {:?}",
                        entry_id,
                        e
                    );
                    *e.current_context()
                })?;
            }

            Result::<_, DatabaseError>::Ok(updated_entry)
        })
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!("Transaction failed while discarding entry for entry_id: {entry_id}")
        })
    }

    pub async fn batch_discard_entries_by_transaction_id(
        conn: &impl WriteConnection,
        transaction_id: &str,
        entry_update: EntryUpdateInternal,
    ) -> StorageResult<Vec<Self>> {
        conn.transaction(|conn| async move {
            let updated_entries = generics::generic_update_with_results::<entry::table, _, _, Self>(
                &conn,
                dsl::logical_transaction_id
                    .eq(transaction_id.to_owned())
                    .and(dsl::status.ne(EntryStatus::Archived)),
                entry_update,
            )
            .await
            .map_err(|e| {
                logging::error!("Error while batch discarding entries for transaction_id: {}: {:?}", transaction_id, e);
                *e.current_context()
            })?;

            future::try_join_all(
                updated_entries
                    .iter()
                    .filter_map(|updated_entry| {
                        updated_entry.discarded_status.map(|original_status| {
                            update_account_balance(
                                &conn,
                                &updated_entry.account_id,
                                BalanceEffect::ArchiveEntry {
                                    entry_type: updated_entry.balance_direction,
                                    original_status,
                                    amount: updated_entry.amount,
                                },
                            )
                        })
                    })
                    .collect::<Vec<_>>(),
            )
            .await
            .map_err(|e| {
                logging::error!("Error updating account balances for batch discard: {:?}", e);
                *e.current_context()
            })?;

            Result::<_, DatabaseError>::Ok(updated_entries)
        })
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!("Transaction failed while batch discarding entries for transaction_id: {transaction_id}")
        })
    }

    pub async fn list_entries_by_ids(
        conn: &impl ReadConnection,
        entry_ids: Vec<String>,
    ) -> StorageResult<Vec<Self>> {
        if entry_ids.is_empty() {
            return Ok(Vec::new());
        }

        let query = dsl::entry.filter(dsl::id.eq_any(entry_ids.clone()));

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| format!("Error while listing entries by IDs: {entry_ids:?}"))
    }

    pub async fn count_linking_pending_by_account_ids(
        conn: &impl ReadConnection,
        account_ids: &[String],
    ) -> StorageResult<i64> {
        let query = dsl::entry
            .filter(dsl::account_id.eq_any(account_ids.to_vec()))
            .filter(dsl::linking_status.eq(DieselEntryLinkingStatus::Pending))
            .count();

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<entry::table, _, _>(
            query.get_result_async::<i64>(conn.inner()),
            generics::db_metrics::DatabaseOperation::Count,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!("Error while counting linking pending entries for account_ids: {account_ids:?}")
        })
    }

    pub async fn list_linking_pending(
        conn: &impl ReadConnection,
        limit: u16,
    ) -> StorageResult<Vec<Self>> {
        entry::table
            .filter(entry::linking_status.eq(DieselEntryLinkingStatus::Pending))
            .order((entry::created_at.asc(), entry::id.asc()))
            .limit(i64::from(limit))
            .load_async(conn.inner())
            .await
            .change_context(DatabaseError::Others)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case(EntryStatus::Posted, BalanceDirection::Credit, 100, BalanceDelta { pending_credits: 0, pending_debits: 0, matched_credits: 0, matched_debits: 0, posted_credits: 100, posted_debits: 0, expected_credits: 0, expected_debits: 0, mismatched_credits: 0, mismatched_debits: 0 })]
    #[case(EntryStatus::Posted, BalanceDirection::Debit, 100, BalanceDelta { pending_credits: 0, pending_debits: 0, matched_credits: 0, matched_debits: 0, posted_credits: 0, posted_debits: 100, expected_credits: 0, expected_debits: 0, mismatched_credits: 0, mismatched_debits: 0 })]
    #[case(EntryStatus::Pending, BalanceDirection::Credit, 100, BalanceDelta { pending_credits: 100, pending_debits: 0,matched_credits: 0, matched_debits: 0, posted_credits: 0, posted_debits: 0, expected_credits: 0, expected_debits: 0, mismatched_credits: 0, mismatched_debits: 0 })]
    #[case(EntryStatus::Pending, BalanceDirection::Debit, 100, BalanceDelta { pending_credits: 0, pending_debits: 100,matched_credits: 0, matched_debits: 0, posted_credits: 0, posted_debits: 0, expected_credits: 0, expected_debits: 0, mismatched_credits: 0, mismatched_debits: 0 })]
    #[case(EntryStatus::Expected, BalanceDirection::Credit, 100, BalanceDelta { pending_credits: 0, pending_debits: 0,matched_credits: 0, matched_debits: 0, posted_credits: 0, posted_debits: 0, expected_credits: 100, expected_debits: 0, mismatched_credits: 0, mismatched_debits: 0 })]
    #[case(EntryStatus::Expected, BalanceDirection::Debit, 100, BalanceDelta { pending_credits: 0, pending_debits: 0,matched_credits: 0, matched_debits: 0, posted_credits: 0, posted_debits: 0, expected_credits: 0, expected_debits: 100, mismatched_credits: 0, mismatched_debits: 0 })]
    #[case(EntryStatus::Mismatched, BalanceDirection::Credit, 100, BalanceDelta { pending_credits: 0, pending_debits: 0,matched_credits: 0, matched_debits: 0, posted_credits: 0, posted_debits: 0, expected_credits: 0, expected_debits: 0, mismatched_credits: 100, mismatched_debits: 0 })]
    #[case(EntryStatus::Mismatched, BalanceDirection::Debit, 100, BalanceDelta { pending_credits: 0, pending_debits: 0,matched_credits: 0, matched_debits: 0, posted_credits: 0, posted_debits: 0, expected_credits: 0, expected_debits: 0, mismatched_credits: 0, mismatched_debits: 100 })]
    #[case(EntryStatus::Archived, BalanceDirection::Credit, 100, BalanceDelta { pending_credits: 0, pending_debits: 0,matched_credits: 0, matched_debits: 0, posted_credits: 0, posted_debits: 0, expected_credits: 0, expected_debits: 0, mismatched_credits: 0, mismatched_debits: 0 })]
    #[case(EntryStatus::Archived, BalanceDirection::Debit, 100, BalanceDelta { pending_credits: 0, pending_debits: 0, matched_credits: 0, matched_debits: 0,posted_credits: 0, posted_debits: 0, expected_credits: 0, expected_debits: 0, mismatched_credits: 0, mismatched_debits: 0 })]
    fn test_calculate_balance_deltas(
        #[case] status: EntryStatus,
        #[case] entry_type: BalanceDirection,
        #[case] amount: i64,
        #[case] expected: BalanceDelta,
    ) {
        let result = calculate_balance_deltas(amount, entry_type, status);
        assert_eq!(result, expected);
    }

    #[rstest]
    #[case(0)]
    #[case(1_000_000_000)] // 1 billion
    #[case(50)]
    fn test_calculate_balance_deltas_various_amounts(#[case] amount: i64) {
        let result =
            calculate_balance_deltas(amount, BalanceDirection::Credit, EntryStatus::Pending);
        assert_eq!(
            result,
            BalanceDelta {
                pending_credits: amount,
                pending_debits: 0,
                posted_credits: 0,
                posted_debits: 0,
                expected_credits: 0,
                expected_debits: 0,
                mismatched_credits: 0,
                mismatched_debits: 0,
                matched_credits: 0,
                matched_debits: 0,
            }
        );

        let result = calculate_balance_deltas(amount, BalanceDirection::Debit, EntryStatus::Posted);
        assert_eq!(
            result,
            BalanceDelta {
                pending_credits: 0,
                pending_debits: 0,
                posted_credits: 0,
                posted_debits: amount,
                expected_credits: 0,
                expected_debits: 0,
                mismatched_credits: 0,
                mismatched_debits: 0,
                matched_credits: 0,
                matched_debits: 0,
            }
        );
    }

    #[rstest]
    #[case(EntryStatus::Pending, EntryStatus::Posted, BalanceDirection::Credit, 100, (-100, 0, 100, 0))]
    #[case(EntryStatus::Pending, EntryStatus::Posted, BalanceDirection::Debit, 100, (0, -100, 0, 100))]
    #[case(EntryStatus::Posted, EntryStatus::Archived, BalanceDirection::Credit, 100, (0, 0, -100, 0))]
    #[case(EntryStatus::Posted, EntryStatus::Archived, BalanceDirection::Debit, 100, (0, 0, 0, -100))]
    #[case(EntryStatus::Pending, EntryStatus::Archived, BalanceDirection::Credit, 100, (-100, 0, 0, 0))]
    #[case(EntryStatus::Pending, EntryStatus::Archived, BalanceDirection::Debit, 100, (0, -100, 0, 0))]
    #[case(EntryStatus::Expected, EntryStatus::Pending, BalanceDirection::Credit, 100, (100, 0, 0, 0))]
    #[case(EntryStatus::Mismatched, EntryStatus::Expected, BalanceDirection::Debit, 100, (0, 0, 0, 0))]
    fn test_status_change_balance_deltas(
        #[case] old_status: EntryStatus,
        #[case] new_status: EntryStatus,
        #[case] entry_type: BalanceDirection,
        #[case] amount: i64,
        #[case] expected_net_change: (i64, i64, i64, i64),
    ) {
        let old_deltas = calculate_balance_deltas(amount, entry_type, old_status);
        let new_deltas = calculate_balance_deltas(amount, entry_type, new_status);

        let net_change = (
            new_deltas.pending_credits - old_deltas.pending_credits,
            new_deltas.pending_debits - old_deltas.pending_debits,
            new_deltas.posted_credits - old_deltas.posted_credits,
            new_deltas.posted_debits - old_deltas.posted_debits,
        );

        assert_eq!(net_change, expected_net_change);
    }

    #[test]
    fn test_balance_deltas_consistency() {
        // Test that the balance calculation logic is consistent
        let amount = 250;

        for status in [
            EntryStatus::Pending,
            EntryStatus::Posted,
            EntryStatus::Expected,
            EntryStatus::Mismatched,
            EntryStatus::Archived,
        ] {
            for entry_type in [BalanceDirection::Credit, BalanceDirection::Debit] {
                let deltas = calculate_balance_deltas(amount, entry_type, status);

                if status == EntryStatus::Archived {
                    assert_eq!(
                        deltas,
                        BalanceDelta {
                            pending_credits: 0,
                            pending_debits: 0,
                            posted_credits: 0,
                            posted_debits: 0,
                            expected_credits: 0,
                            expected_debits: 0,
                            mismatched_credits: 0,
                            mismatched_debits: 0,
                            matched_credits: 0,
                            matched_debits: 0,
                        }
                    );
                } else {
                    // Each status should only affect its specific balance type
                    match status {
                        EntryStatus::Pending => {
                            if entry_type == BalanceDirection::Credit {
                                assert_eq!(deltas.pending_credits, amount);
                                assert_eq!(deltas.pending_debits, 0);
                            } else {
                                assert_eq!(deltas.pending_credits, 0);
                                assert_eq!(deltas.pending_debits, amount);
                            }
                            assert_eq!(deltas.posted_credits, 0);
                            assert_eq!(deltas.posted_debits, 0);
                            assert_eq!(deltas.expected_credits, 0);
                            assert_eq!(deltas.expected_debits, 0);
                            assert_eq!(deltas.mismatched_credits, 0);
                            assert_eq!(deltas.mismatched_debits, 0);
                            assert_eq!(deltas.matched_credits, 0);
                            assert_eq!(deltas.matched_debits, 0);
                        }
                        EntryStatus::Posted => {
                            if entry_type == BalanceDirection::Credit {
                                assert_eq!(deltas.posted_credits, amount);
                                assert_eq!(deltas.posted_debits, 0);
                            } else {
                                assert_eq!(deltas.posted_credits, 0);
                                assert_eq!(deltas.posted_debits, amount);
                            }
                            assert_eq!(deltas.pending_credits, 0);
                            assert_eq!(deltas.pending_debits, 0);
                            assert_eq!(deltas.expected_credits, 0);
                            assert_eq!(deltas.expected_debits, 0);
                            assert_eq!(deltas.mismatched_credits, 0);
                            assert_eq!(deltas.mismatched_debits, 0);
                            assert_eq!(deltas.matched_credits, 0);
                            assert_eq!(deltas.matched_debits, 0);
                        }
                        EntryStatus::Matched => {
                            assert_eq!(deltas.posted_credits, 0);
                            assert_eq!(deltas.posted_debits, 0);
                            assert_eq!(deltas.pending_credits, 0);
                            assert_eq!(deltas.pending_debits, 0);
                            assert_eq!(deltas.expected_credits, 0);
                            assert_eq!(deltas.expected_debits, 0);
                            assert_eq!(deltas.mismatched_credits, 0);
                            assert_eq!(deltas.mismatched_debits, 0);
                            if entry_type == BalanceDirection::Credit {
                                assert_eq!(deltas.matched_credits, amount);
                                assert_eq!(deltas.matched_debits, 0);
                            } else {
                                assert_eq!(deltas.matched_credits, 0);
                                assert_eq!(deltas.matched_debits, amount);
                            }
                        }
                        EntryStatus::Expected => {
                            if entry_type == BalanceDirection::Credit {
                                assert_eq!(deltas.expected_credits, amount);
                                assert_eq!(deltas.expected_debits, 0);
                            } else {
                                assert_eq!(deltas.expected_credits, 0);
                                assert_eq!(deltas.expected_debits, amount);
                            }
                            assert_eq!(deltas.pending_credits, 0);
                            assert_eq!(deltas.pending_debits, 0);
                            assert_eq!(deltas.posted_credits, 0);
                            assert_eq!(deltas.posted_debits, 0);
                            assert_eq!(deltas.mismatched_credits, 0);
                            assert_eq!(deltas.mismatched_debits, 0);
                            assert_eq!(deltas.matched_credits, 0);
                            assert_eq!(deltas.matched_debits, 0);
                        }
                        EntryStatus::Mismatched => {
                            if entry_type == BalanceDirection::Credit {
                                assert_eq!(deltas.mismatched_credits, amount);
                                assert_eq!(deltas.mismatched_debits, 0);
                            } else {
                                assert_eq!(deltas.mismatched_credits, 0);
                                assert_eq!(deltas.mismatched_debits, amount);
                            }
                            assert_eq!(deltas.pending_credits, 0);
                            assert_eq!(deltas.pending_debits, 0);
                            assert_eq!(deltas.posted_credits, 0);
                            assert_eq!(deltas.posted_debits, 0);
                            assert_eq!(deltas.expected_credits, 0);
                            assert_eq!(deltas.expected_debits, 0);
                            assert_eq!(deltas.matched_credits, 0);
                            assert_eq!(deltas.matched_debits, 0);
                        }
                        EntryStatus::Archived => {
                            // Archived entries shouldn't affect any balances - this is tested above
                        }
                        EntryStatus::Void => {
                            // Void entries shouldn't affect any balances
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn test_balance_deltas_status_separation() {
        // Test that each status only affects its specific balance type
        let amount = 100;

        let posted_deltas =
            calculate_balance_deltas(amount, BalanceDirection::Credit, EntryStatus::Posted);
        assert_eq!(posted_deltas.posted_credits, amount);
        assert_eq!(posted_deltas.pending_credits, 0);
        assert_eq!(posted_deltas.expected_credits, 0);
        assert_eq!(posted_deltas.mismatched_credits, 0);

        let expected_deltas =
            calculate_balance_deltas(amount, BalanceDirection::Credit, EntryStatus::Expected);
        assert_eq!(expected_deltas.expected_credits, amount);
        assert_eq!(expected_deltas.pending_credits, 0);
        assert_eq!(expected_deltas.posted_credits, 0);
        assert_eq!(expected_deltas.mismatched_credits, 0);
    }

    #[test]
    fn test_complex_status_transitions() {
        // Test complex status transitions that might happen in real scenarios
        let amount = 500;
        let entry_type = BalanceDirection::Credit;

        // Scenario: Entry goes from Expected -> Pending -> Posted -> Archived
        let expected_deltas = calculate_balance_deltas(amount, entry_type, EntryStatus::Expected);
        let pending_deltas = calculate_balance_deltas(amount, entry_type, EntryStatus::Pending);
        let posted_deltas = calculate_balance_deltas(amount, entry_type, EntryStatus::Posted);
        let archived_deltas = calculate_balance_deltas(amount, entry_type, EntryStatus::Archived);

        // Expected -> Pending: should move from expected to pending balances
        let expected_to_pending = (
            pending_deltas.pending_credits - expected_deltas.pending_credits,
            pending_deltas.pending_debits - expected_deltas.pending_debits,
            pending_deltas.posted_credits - expected_deltas.posted_credits,
            pending_deltas.posted_debits - expected_deltas.posted_debits,
        );
        assert_eq!(expected_to_pending, (amount, 0, 0, 0));

        // Pending -> Posted: should move from pending to posted balances
        let pending_to_posted = (
            posted_deltas.pending_credits - pending_deltas.pending_credits,
            posted_deltas.pending_debits - pending_deltas.pending_debits,
            posted_deltas.posted_credits - pending_deltas.posted_credits,
            posted_deltas.posted_debits - pending_deltas.posted_debits,
        );
        assert_eq!(pending_to_posted, (-amount, 0, amount, 0));

        // Posted -> Archived: should remove from posted balances only
        let posted_to_archived = (
            archived_deltas.pending_credits - posted_deltas.pending_credits,
            archived_deltas.pending_debits - posted_deltas.pending_debits,
            archived_deltas.posted_credits - posted_deltas.posted_credits,
            archived_deltas.posted_debits - posted_deltas.posted_debits,
        );
        assert_eq!(posted_to_archived, (0, 0, -amount, 0));
    }

    #[test]
    fn test_batch_balance_aggregation_logic() {
        // Test the logic used in batch operations for aggregating balance changes
        use std::collections::HashMap;

        type BalanceChanges = (i64, i64, i64, i64, i64, i64, i64, i64);
        let mut account_changes: HashMap<String, BalanceChanges> = HashMap::new();
        let account_id = "test_account".to_string();

        // Simulate multiple entries affecting the same account
        let entries = vec![
            (100, BalanceDirection::Credit, EntryStatus::Pending),
            (200, BalanceDirection::Debit, EntryStatus::Pending),
            (150, BalanceDirection::Credit, EntryStatus::Posted),
        ];

        for (amount, entry_type, status) in entries {
            let deltas = calculate_balance_deltas(amount, entry_type, status);

            let totals = account_changes
                .entry(account_id.clone())
                .or_insert((0, 0, 0, 0, 0, 0, 0, 0));
            totals.0 += deltas.pending_credits;
            totals.1 += deltas.pending_debits;
            totals.2 += deltas.posted_credits;
            totals.3 += deltas.posted_debits;
            totals.4 += deltas.expected_credits;
            totals.5 += deltas.expected_debits;
            totals.6 += deltas.mismatched_credits;
            totals.7 += deltas.mismatched_debits;
        }

        let final_totals = account_changes.get(&account_id).unwrap();
        // Expected: pending_credits = 100, pending_debits = 200, posted_credits = 150, posted_debits = 0, expected_credits = 0, expected_debits = 0, mismatched_credits = 0, mismatched_debits = 0
        assert_eq!(*final_totals, (100, 200, 150, 0, 0, 0, 0, 0));
    }
}
