use async_trait::async_trait;
use diesel_models::entry::Entry;
use error_stack::ResultExt;
use storage_impl::entry::EntryReadInterface;

use crate::{
    domain::{
        lane_processor::lane_work::{LaneWork, LaneWorkError, LaneWorkResult, ProcessorType},
        linking_processor::{lanes::LinkingLane, process_entry_linking_core},
    },
    routes::AppState,
};

#[derive(Clone)]
pub struct EntryLinkingLaneWork {
    state: AppState,
}

impl EntryLinkingLaneWork {
    pub fn new(state: AppState) -> Self {
        Self { state }
    }
}

#[async_trait]
impl LaneWork for EntryLinkingLaneWork {
    type ProcessorLane = LinkingLane;
    type PendingInput = Entry;

    const PROCESSOR_TYPE: ProcessorType = ProcessorType::Linking;

    fn pending_input_id(entry: &Entry) -> &str {
        &entry.id
    }

    async fn lanes_with_pending_inputs(&self) -> LaneWorkResult<Vec<LinkingLane>> {
        let account_ids_with_pending_entries = self
            .state
            .store
            .list_account_ids_with_linking_pending_entries()
            .await
            .change_context(LaneWorkError::Discovery)?;

        Ok(account_ids_with_pending_entries
            .into_iter()
            .map(LinkingLane::new)
            .collect())
    }

    async fn find_oldest_pending_input_of_lane(
        &self,
        lane: &LinkingLane,
    ) -> LaneWorkResult<Option<Entry>> {
        self.state
            .store
            .find_oldest_linking_pending_entry_of_account(&lane.account_id)
            .await
            .change_context(LaneWorkError::InputLookup)
    }

    async fn find_oldest_pending_input_of_any_lane(&self) -> LaneWorkResult<Option<Entry>> {
        self.state
            .store
            .find_oldest_linking_pending_entry()
            .await
            .change_context(LaneWorkError::InputLookup)
    }

    async fn process_input(&self, entry: Entry) -> LaneWorkResult<()> {
        Box::pin(process_entry_linking_core(&self.state, entry))
            .await
            .change_context(LaneWorkError::Processing)?;

        Ok(())
    }
}
