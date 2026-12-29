use async_trait::async_trait;
use common_types::{
    entry::{EntryListFilters, EntryListSortField, ListEntriesFilters},
    entry_linking::ListLinkingEntriesFilters,
    pagination::PaginationQuery,
};
use diesel_models::{
    entry::{Entry, EntryNew, EntryPage, EntryUpdate},
    StorageResult,
};

use crate::Store;

#[async_trait]
pub trait EntryReadInterface {
    async fn list_entries_by_primary_ids_and_profile(
        &self,
        ids: &[String],
        profile_id: &str,
        limit: Option<i64>,
    ) -> StorageResult<Vec<Entry>>;

    async fn list_entries_by_profile_id_and_linking_filters(
        &self,
        profile_id: &str,
        linking_filters: ListLinkingEntriesFilters,
        limit: Option<i64>,
    ) -> StorageResult<Vec<Entry>>;

    async fn find_entry_by_id(&self, entry_id: &str) -> StorageResult<Entry>;

    async fn list_entries_by_account_id(
        &self,
        account_id: &str,
        filters: ListEntriesFilters,
    ) -> StorageResult<Vec<Entry>>;

    async fn list_entries_by_transaction_id_and_version(
        &self,
        transaction_id: &str,
        version: Option<i32>,
    ) -> StorageResult<Vec<Entry>>;

    async fn list_expected_entries_by_transaction_id_version_and_account(
        &self,
        transaction_id: &str,
        version: i32,
        account_id: &str,
    ) -> StorageResult<Vec<Entry>>;

    async fn find_first_pending_source_by_transaction_id_and_version(
        &self,
        transaction_id: &str,
        version: i32,
        source_account_id: &str,
    ) -> StorageResult<Entry>;

    async fn list_entries_by_ids(&self, entry_ids: Vec<String>) -> StorageResult<Vec<Entry>>;

    async fn list_entries(
        &self,
        filters: EntryListFilters,
        pagination: PaginationQuery<EntryListSortField>,
    ) -> StorageResult<EntryPage>;

    async fn find_oldest_linking_pending_entry(&self) -> StorageResult<Option<Entry>>;

    async fn find_oldest_linking_pending_entry_of_account(
        &self,
        account_id: &str,
    ) -> StorageResult<Option<Entry>>;

    async fn list_account_ids_with_linking_pending_entries(&self) -> StorageResult<Vec<String>>;

    async fn count_linking_pending_entries_by_account_ids(
        &self,
        account_ids: &[String],
    ) -> StorageResult<i64>;
}

#[async_trait]
pub trait EntryWriteInterface {
    async fn insert_entry(&self, entry: EntryNew) -> StorageResult<Entry>;

    async fn update_entry_by_id(&self, entry_id: &str, update: EntryUpdate)
        -> StorageResult<Entry>;
}

#[async_trait]
impl EntryReadInterface for Store {
    async fn list_entries_by_primary_ids_and_profile(
        &self,
        ids: &[String],
        profile_id: &str,
        limit: Option<i64>,
    ) -> StorageResult<Vec<Entry>> {
        let conn = self.read_conn().await?;
        Entry::list_by_primary_ids_and_profile(&conn, ids, profile_id, limit).await
    }

    async fn list_entries_by_profile_id_and_linking_filters(
        &self,
        profile_id: &str,
        linking_filters: ListLinkingEntriesFilters,
        limit: Option<i64>,
    ) -> StorageResult<Vec<Entry>> {
        let conn = self.read_conn().await?;
        Entry::list_by_profile_id_and_linking_filters(&conn, profile_id, linking_filters, limit)
            .await
    }

    async fn find_entry_by_id(&self, entry_id: &str) -> StorageResult<Entry> {
        let conn = self.read_conn().await?;
        Entry::find_by_entry_id(&conn, entry_id.to_string()).await
    }

    async fn list_entries_by_account_id(
        &self,
        account_id: &str,
        filters: ListEntriesFilters,
    ) -> StorageResult<Vec<Entry>> {
        let conn = self.read_conn().await?;
        Entry::list_by_account_id(&conn, account_id, filters).await
    }

    async fn list_entries_by_transaction_id_and_version(
        &self,
        transaction_id: &str,
        version: Option<i32>,
    ) -> StorageResult<Vec<Entry>> {
        let conn = self.read_conn().await?;
        Entry::list_by_transaction_id_and_version(&conn, transaction_id, version).await
    }

    async fn list_expected_entries_by_transaction_id_version_and_account(
        &self,
        transaction_id: &str,
        version: i32,
        account_id: &str,
    ) -> StorageResult<Vec<Entry>> {
        let conn = self.read_conn().await?;
        Entry::list_expected_by_transaction_id_version_and_account(
            &conn,
            transaction_id,
            version,
            account_id,
        )
        .await
    }

    async fn find_first_pending_source_by_transaction_id_and_version(
        &self,
        transaction_id: &str,
        version: i32,
        source_account_id: &str,
    ) -> StorageResult<Entry> {
        let conn = self.read_conn().await?;
        Entry::find_first_pending_source_by_transaction_id_and_version(
            &conn,
            transaction_id,
            version,
            source_account_id,
        )
        .await
    }

    async fn list_entries_by_ids(&self, entry_ids: Vec<String>) -> StorageResult<Vec<Entry>> {
        let conn = self.read_conn().await?;
        Entry::list_entries_by_ids(&conn, entry_ids).await
    }

    async fn list_entries(
        &self,
        filters: EntryListFilters,
        pagination: PaginationQuery<EntryListSortField>,
    ) -> StorageResult<EntryPage> {
        let conn = self.read_conn().await?;
        Entry::list_paginated(&conn, filters, pagination).await
    }

    async fn find_oldest_linking_pending_entry(&self) -> StorageResult<Option<Entry>> {
        let conn = self.read_conn().await?;
        Entry::find_oldest_linking_pending(&conn).await
    }

    async fn find_oldest_linking_pending_entry_of_account(
        &self,
        account_id: &str,
    ) -> StorageResult<Option<Entry>> {
        let conn = self.read_conn().await?;
        Entry::find_oldest_linking_pending_by_account_id(&conn, account_id).await
    }

    async fn list_account_ids_with_linking_pending_entries(&self) -> StorageResult<Vec<String>> {
        let conn = self.read_conn().await?;
        Entry::list_account_ids_with_linking_pending(&conn).await
    }

    async fn count_linking_pending_entries_by_account_ids(
        &self,
        account_ids: &[String],
    ) -> StorageResult<i64> {
        let conn = self.read_conn().await?;
        Entry::count_linking_pending_by_account_ids(&conn, account_ids).await
    }
}

#[async_trait]
impl EntryWriteInterface for Store {
    async fn insert_entry(&self, entry: EntryNew) -> StorageResult<Entry> {
        let conn = self.write_conn().await?;
        entry.insert(&conn).await
    }

    async fn update_entry_by_id(
        &self,
        entry_id: &str,
        update: EntryUpdate,
    ) -> StorageResult<Entry> {
        let conn = self.write_conn().await?;
        Entry::update_by_id(&conn, entry_id, update.into()).await
    }
}
