use async_trait::async_trait;
use diesel_models::entry_link::EntryLink;
use error_stack::ResultExt;
use recon_domain_models::entry_link::DomainEntryLink;
use storage_impl::entry_link::EntryLinkReadInterface;

use crate::{
    domain::{
        flow_processor::{lanes::FlowLane, process_entry_link_core},
        lane_processor::lane_work::{LaneWork, LaneWorkError, LaneWorkResult, ProcessorType},
    },
    routes::AppState,
};

#[derive(Clone)]
pub struct EntryLinkFlowLaneWork {
    state: AppState,
}

impl EntryLinkFlowLaneWork {
    pub fn new(state: AppState) -> Self {
        Self { state }
    }
}

#[async_trait]
impl LaneWork for EntryLinkFlowLaneWork {
    type ProcessorLane = FlowLane;
    type PendingInput = EntryLink;

    const PROCESSOR_TYPE: ProcessorType = ProcessorType::Flow;

    fn pending_input_id(entry_link: &EntryLink) -> &str {
        &entry_link.id
    }

    async fn lanes_with_pending_inputs(&self) -> LaneWorkResult<Vec<FlowLane>> {
        let profile_ids_with_pending_entry_links = self
            .state
            .store
            .list_profile_ids_with_flow_pending_entry_links()
            .await
            .change_context(LaneWorkError::Discovery)?;

        Ok(profile_ids_with_pending_entry_links
            .into_iter()
            .map(FlowLane::new)
            .collect())
    }

    async fn find_oldest_pending_input_of_lane(
        &self,
        lane: &FlowLane,
    ) -> LaneWorkResult<Option<EntryLink>> {
        self.state
            .store
            .find_oldest_flow_pending_entry_link_of_profile(&lane.profile_id)
            .await
            .change_context(LaneWorkError::InputLookup)
    }

    async fn find_oldest_pending_input_of_any_lane(&self) -> LaneWorkResult<Option<EntryLink>> {
        self.state
            .store
            .find_oldest_flow_pending_entry_link()
            .await
            .change_context(LaneWorkError::InputLookup)
    }

    async fn process_input(&self, entry_link: EntryLink) -> LaneWorkResult<()> {
        Box::pin(process_entry_link_core(
            &self.state,
            DomainEntryLink::from(entry_link),
        ))
        .await
        .change_context(LaneWorkError::Processing)?;

        Ok(())
    }
}
