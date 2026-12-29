use async_trait::async_trait;
use common_types::flow::ListFlowEntryLinksFilters;
use diesel_models::{
    entry::Entry,
    entry_link::{EntryLink, EntryLinkUpdate, TransactionEdgeRow, WalkDirection},
    StorageResult,
};

use crate::Store;

#[async_trait]
pub trait EntryLinkReadInterface {
    async fn list_entry_links_by_primary_ids_and_profile(
        &self,
        ids: &[String],
        profile_id: &str,
        limit: Option<i64>,
    ) -> StorageResult<Vec<EntryLink>>;

    async fn list_flow_entry_links_by_profile_id(
        &self,
        profile_id: &str,
        filters: ListFlowEntryLinksFilters,
        limit: Option<i64>,
    ) -> StorageResult<Vec<EntryLink>>;

    async fn list_linked_entries_by_entry_id_and_profile_id(
        &self,
        entry_id: &str,
        profile_id: &str,
    ) -> StorageResult<Vec<(EntryLink, Entry)>>;

    async fn find_entry_link_by_id(&self, entry_link_id: &str) -> StorageResult<EntryLink>;

    async fn find_entry_link_by_profile_and_id(
        &self,
        profile_id: &str,
        entry_link_id: &str,
    ) -> StorageResult<EntryLink>;

    async fn find_oldest_flow_pending_entry_link(&self) -> StorageResult<Option<EntryLink>>;

    async fn find_oldest_flow_pending_entry_link_of_profile(
        &self,
        profile_id: &str,
    ) -> StorageResult<Option<EntryLink>>;

    async fn list_profile_ids_with_flow_pending_entry_links(&self) -> StorageResult<Vec<String>>;

    async fn count_flow_pending_entry_links_by_profile_id(
        &self,
        profile_id: &str,
    ) -> StorageResult<i64>;

    async fn list_transaction_edges(
        &self,
        transaction_ids: &[String],
        link_config_ids: &[String],
        direction: WalkDirection,
    ) -> StorageResult<Vec<TransactionEdgeRow>>;
}

#[async_trait]
pub trait EntryLinkWriteInterface {
    async fn update_pending_entry_link_flows(
        &self,
        profile_id: &str,
        link_config_id: Option<String>,
        limit: i64,
        update: EntryLinkUpdate,
    ) -> StorageResult<Vec<String>>;

    async fn update_entry_link_by_id(
        &self,
        entry_link_id: &str,
        update: EntryLinkUpdate,
    ) -> StorageResult<EntryLink>;
}

#[async_trait]
impl EntryLinkReadInterface for Store {
    async fn list_entry_links_by_primary_ids_and_profile(
        &self,
        ids: &[String],
        profile_id: &str,
        limit: Option<i64>,
    ) -> StorageResult<Vec<EntryLink>> {
        let conn = self.read_conn().await?;
        EntryLink::list_by_primary_ids_and_profile(&conn, ids, profile_id, limit).await
    }

    async fn list_flow_entry_links_by_profile_id(
        &self,
        profile_id: &str,
        filters: ListFlowEntryLinksFilters,
        limit: Option<i64>,
    ) -> StorageResult<Vec<EntryLink>> {
        let conn = self.read_conn().await?;
        EntryLink::list_flow_by_profile_id(&conn, profile_id, filters, limit).await
    }

    async fn list_linked_entries_by_entry_id_and_profile_id(
        &self,
        entry_id: &str,
        profile_id: &str,
    ) -> StorageResult<Vec<(EntryLink, Entry)>> {
        let conn = self.read_conn().await?;
        EntryLink::list_linked_entries_by_entry_id_and_profile_id(&conn, entry_id, profile_id).await
    }

    async fn find_entry_link_by_id(&self, entry_link_id: &str) -> StorageResult<EntryLink> {
        let conn = self.read_conn().await?;
        EntryLink::find_by_id(&conn, entry_link_id).await
    }

    async fn find_entry_link_by_profile_and_id(
        &self,
        profile_id: &str,
        entry_link_id: &str,
    ) -> StorageResult<EntryLink> {
        let conn = self.read_conn().await?;
        EntryLink::find_by_profile_and_id(&conn, profile_id, entry_link_id).await
    }

    async fn find_oldest_flow_pending_entry_link(&self) -> StorageResult<Option<EntryLink>> {
        let conn = self.read_conn().await?;
        EntryLink::find_oldest_flow_pending(&conn).await
    }

    async fn find_oldest_flow_pending_entry_link_of_profile(
        &self,
        profile_id: &str,
    ) -> StorageResult<Option<EntryLink>> {
        let conn = self.read_conn().await?;
        EntryLink::find_oldest_flow_pending_by_profile_id(&conn, profile_id).await
    }

    async fn list_profile_ids_with_flow_pending_entry_links(&self) -> StorageResult<Vec<String>> {
        let conn = self.read_conn().await?;
        EntryLink::list_profile_ids_with_flow_pending(&conn).await
    }

    async fn count_flow_pending_entry_links_by_profile_id(
        &self,
        profile_id: &str,
    ) -> StorageResult<i64> {
        let conn = self.read_conn().await?;
        EntryLink::count_flow_pending_by_profile_id(&conn, profile_id).await
    }

    async fn list_transaction_edges(
        &self,
        transaction_ids: &[String],
        link_config_ids: &[String],
        direction: WalkDirection,
    ) -> StorageResult<Vec<TransactionEdgeRow>> {
        let conn = self.read_conn().await?;
        EntryLink::list_transaction_edges(&conn, transaction_ids, link_config_ids, direction).await
    }
}

#[async_trait]
impl EntryLinkWriteInterface for Store {
    async fn update_pending_entry_link_flows(
        &self,
        profile_id: &str,
        link_config_id: Option<String>,
        limit: i64,
        update: EntryLinkUpdate,
    ) -> StorageResult<Vec<String>> {
        let conn = self.write_conn().await?;
        EntryLink::update_pending_flows(&conn, profile_id, link_config_id, limit, update.into())
            .await
    }

    async fn update_entry_link_by_id(
        &self,
        entry_link_id: &str,
        update: EntryLinkUpdate,
    ) -> StorageResult<EntryLink> {
        let conn = self.write_conn().await?;
        EntryLink::update_by_id(&conn, entry_link_id, update.into()).await
    }
}
