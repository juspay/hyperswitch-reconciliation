use async_trait::async_trait;
use error_stack::Report;
use recon_env::logging;
use thiserror::Error;

use crate::domain::lane_processor::lane::Lane;

#[derive(Debug, Error)]
pub enum LaneWorkError {
    #[error("Failed to find the lanes with pending inputs")]
    Discovery,
    #[error("Failed to find the oldest pending input")]
    InputLookup,
    #[error("Failed to process a pending input")]
    Processing,
}

pub type LaneWorkResult<T> = Result<T, Report<LaneWorkError>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, strum::Display)]
pub enum ProcessorType {
    Recon,
    Linking,
    Flow,
}

#[async_trait]
pub trait LaneWork: Clone + Send + Sync + 'static {
    type ProcessorLane: Lane;
    type PendingInput: Send;

    const PROCESSOR_TYPE: ProcessorType;

    fn pending_input_id(pending_input: &Self::PendingInput) -> &str;

    async fn lanes_with_pending_inputs(&self) -> LaneWorkResult<Vec<Self::ProcessorLane>>;

    async fn find_oldest_pending_input_of_lane(
        &self,
        lane: &Self::ProcessorLane,
    ) -> LaneWorkResult<Option<Self::PendingInput>>;

    async fn find_oldest_pending_input_of_any_lane(
        &self,
    ) -> LaneWorkResult<Option<Self::PendingInput>>;

    async fn process_input(&self, pending_input: Self::PendingInput) -> LaneWorkResult<()>;
}

pub async fn process_pending_input<Work: LaneWork>(
    work: &Work,
    pending_input: Work::PendingInput,
) -> LaneWorkResult<()> {
    let processor_type = Work::PROCESSOR_TYPE;
    let pending_input_id = Work::pending_input_id(&pending_input).to_owned();

    logging::info!("{processor_type} processor found pending input {pending_input_id}");
    work.process_input(pending_input).await?;
    logging::info!("{processor_type} processor processed input {pending_input_id}");

    Ok(())
}
