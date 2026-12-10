use async_trait::async_trait;
use common_enums::DieselEntryLinkFlowStatus;
use common_types::flow::EntryLinkFlowData;
use diesel_models::{
    entry::Entry,
    entry_link::{EntryLink, EntryLinkUpdate, TransactionEdgeRow, WalkDirection},
    StorageResult,
};

use crate::Store;

#[async_trait]
pub trait EntryLinkReadInterface {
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

    async fn list_flow_pending_entry_links(&self, limit: u16) -> StorageResult<Vec<EntryLink>>;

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
    async fn update_entry_link_by_id(
        &self,
        entry_link_id: &str,
        update: EntryLinkUpdate,
    ) -> StorageResult<EntryLink>;

    async fn update_entry_link_flow_by_status(
        &self,
        flow_status: DieselEntryLinkFlowStatus,
        cursor: Option<String>,
        flow_data: EntryLinkFlowData,
        limit: u16,
    ) -> StorageResult<Vec<String>>;
}

#[async_trait]
impl EntryLinkReadInterface for Store {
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

    async fn list_flow_pending_entry_links(&self, limit: u16) -> StorageResult<Vec<EntryLink>> {
        let conn = self.read_conn().await?;
        EntryLink::list_flow_pending(&conn, limit).await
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
    async fn update_entry_link_by_id(
        &self,
        entry_link_id: &str,
        update: EntryLinkUpdate,
    ) -> StorageResult<EntryLink> {
        let conn = self.write_conn().await?;
        EntryLink::update_by_id(&conn, entry_link_id, update.into()).await
    }

    async fn update_entry_link_flow_by_status(
        &self,
        flow_status: DieselEntryLinkFlowStatus,
        cursor: Option<String>,
        flow_data: EntryLinkFlowData,
        limit: u16,
    ) -> StorageResult<Vec<String>> {
        let conn = self.write_conn().await?;
        EntryLink::update_flow_by_status(
            &conn,
            flow_status,
            cursor,
            EntryLinkUpdate::FlowUpdate { data: flow_data }.into(),
            limit,
        )
        .await
    }
}
