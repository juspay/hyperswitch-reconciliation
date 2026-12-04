use async_trait::async_trait;
use diesel_models::{
    entry::Entry,
    entry_link::{DieselEntryLink, EntryLinkUpdate, TransactionEdgeRow, WalkDirection},
    StorageResult,
};

use crate::Store;

#[async_trait]
pub trait EntryLinkReadInterface {
    async fn list_linked_entries_by_entry_id_and_profile_id(
        &self,
        entry_id: &str,
        profile_id: &str,
    ) -> StorageResult<Vec<(DieselEntryLink, Entry)>>;

    async fn find_entry_link_by_id(&self, entry_link_id: &str) -> StorageResult<DieselEntryLink>;

    async fn find_entry_link_by_profile_and_id(
        &self,
        profile_id: &str,
        entry_link_id: &str,
    ) -> StorageResult<DieselEntryLink>;

    async fn list_flow_pending_entry_links(
        &self,
        limit: u16,
    ) -> StorageResult<Vec<DieselEntryLink>>;

    async fn list_transaction_edges(
        &self,
        transaction_ids: &[String],
        link_config_ids: &[String],
        direction: WalkDirection,
    ) -> StorageResult<Vec<TransactionEdgeRow>>;

    async fn exists_processed_entry_link_between_transactions(
        &self,
        link_config_id: &str,
        upstream_transaction_id: &str,
        downstream_transaction_id: &str,
    ) -> StorageResult<bool>;
}

#[async_trait]
pub trait EntryLinkWriteInterface {
    async fn update_entry_link_by_id(
        &self,
        entry_link_id: &str,
        update: EntryLinkUpdate,
    ) -> StorageResult<DieselEntryLink>;
}

#[async_trait]
impl EntryLinkReadInterface for Store {
    async fn list_linked_entries_by_entry_id_and_profile_id(
        &self,
        entry_id: &str,
        profile_id: &str,
    ) -> StorageResult<Vec<(DieselEntryLink, Entry)>> {
        let conn = self.read_conn().await?;
        DieselEntryLink::list_linked_entries_by_entry_id_and_profile_id(&conn, entry_id, profile_id)
            .await
    }

    async fn find_entry_link_by_id(&self, entry_link_id: &str) -> StorageResult<DieselEntryLink> {
        let conn = self.read_conn().await?;
        DieselEntryLink::find_by_id(&conn, entry_link_id).await
    }

    async fn find_entry_link_by_profile_and_id(
        &self,
        profile_id: &str,
        entry_link_id: &str,
    ) -> StorageResult<DieselEntryLink> {
        let conn = self.read_conn().await?;
        DieselEntryLink::find_by_profile_and_id(&conn, profile_id, entry_link_id).await
    }

    async fn list_flow_pending_entry_links(
        &self,
        limit: u16,
    ) -> StorageResult<Vec<DieselEntryLink>> {
        let conn = self.read_conn().await?;
        DieselEntryLink::list_flow_pending(&conn, limit).await
    }

    async fn list_transaction_edges(
        &self,
        transaction_ids: &[String],
        link_config_ids: &[String],
        direction: WalkDirection,
    ) -> StorageResult<Vec<TransactionEdgeRow>> {
        let conn = self.read_conn().await?;
        DieselEntryLink::list_transaction_edges(&conn, transaction_ids, link_config_ids, direction)
            .await
    }

    async fn exists_processed_entry_link_between_transactions(
        &self,
        link_config_id: &str,
        upstream_transaction_id: &str,
        downstream_transaction_id: &str,
    ) -> StorageResult<bool> {
        let conn = self.read_conn().await?;
        DieselEntryLink::exists_processed_between_transactions(
            &conn,
            link_config_id,
            upstream_transaction_id,
            downstream_transaction_id,
        )
        .await
    }
}

#[async_trait]
impl EntryLinkWriteInterface for Store {
    async fn update_entry_link_by_id(
        &self,
        entry_link_id: &str,
        update: EntryLinkUpdate,
    ) -> StorageResult<DieselEntryLink> {
        let conn = self.write_conn().await?;
        DieselEntryLink::update_by_id(&conn, entry_link_id, update.into()).await
    }
}
