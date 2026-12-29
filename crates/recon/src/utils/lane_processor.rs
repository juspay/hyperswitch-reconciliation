use std::{num::NonZeroU32, time::Duration};

use api_models::lane_processor::{
    ProcessorActivityResponse, ProcessorStatusRequest, ProcessorStatusResponse,
};
use error_stack::{Report, ResultExt};

use crate::domain::lane_processor::processor_settings::{
    ProcessorHandle, ProcessorSettingsError, ProcessorSettingsResult, ProcessorStatus,
    MAX_ACTIVE_LANES,
};

pub fn apply_processor_status_request<ProcessorLane, Status>(
    processor: &ProcessorHandle<ProcessorLane>,
    request: ProcessorStatusRequest<Status>,
) -> ProcessorSettingsResult<()>
where
    ProcessorLane: Clone,
    Status: Into<ProcessorStatus>,
{
    if !processor.processor_is_alive() {
        return Err(Report::new(ProcessorSettingsError::ProcessorNotAlive));
    }
    if let Some(max_active_lanes) = request.max_active_lanes {
        if max_active_lanes.get() > MAX_ACTIVE_LANES {
            return Err(Report::new(ProcessorSettingsError::TooManyActiveLanes));
        }
    }

    processor.update_settings(|settings| {
        if let Some(status) = request.status {
            settings.status = status.into();
        }
        if let Some(processing_mode) = request.processing_mode {
            settings.processing_mode = processing_mode;
        }
        if let Some(max_active_lanes) = request.max_active_lanes {
            settings.max_active_lanes = usize::from(max_active_lanes.get());
        }
        if let Some(idle_poll_interval) = request.idle_poll_interval_ms {
            settings.idle_poll_interval = duration_from_millis(idle_poll_interval);
        }
        if let Some(discovery_interval) = request.discovery_interval_ms {
            settings.discovery_interval = duration_from_millis(discovery_interval);
        }
        if let Some(min_discovery_gap) = request.min_discovery_gap_ms {
            settings.min_discovery_gap = duration_from_millis(min_discovery_gap);
        }
        if let Some(lane_turn_budget) = request.lane_turn_budget_ms {
            settings.lane_turn_budget = duration_from_millis(lane_turn_budget);
        }
    });

    Ok(())
}

pub fn processor_status_response<ProcessorLane, Status, LaneResponse>(
    processor: &ProcessorHandle<ProcessorLane>,
) -> ProcessorSettingsResult<ProcessorStatusResponse<Status, LaneResponse>>
where
    ProcessorLane: Clone,
    Status: From<ProcessorStatus>,
    LaneResponse: From<ProcessorLane>,
{
    let settings = processor.settings();
    let activity = processor.activity();
    let max_active_lanes = u16::try_from(settings.max_active_lanes)
        .change_context(ProcessorSettingsError::StatusValueOutOfRange)?;
    let lanes_waiting = u64::try_from(activity.lanes_waiting)
        .change_context(ProcessorSettingsError::StatusValueOutOfRange)?;

    Ok(ProcessorStatusResponse {
        status: settings.status.into(),
        processing_mode: settings.processing_mode,
        max_active_lanes,
        idle_poll_interval_ms: whole_millis(settings.idle_poll_interval)?,
        discovery_interval_ms: whole_millis(settings.discovery_interval)?,
        min_discovery_gap_ms: whole_millis(settings.min_discovery_gap)?,
        lane_turn_budget_ms: whole_millis(settings.lane_turn_budget)?,
        activity: ProcessorActivityResponse {
            lanes_being_worked: activity
                .lanes_being_worked
                .into_iter()
                .map(LaneResponse::from)
                .collect(),
            lanes_waiting,
            last_discovery_at: activity.last_discovery_at,
        },
    })
}

fn duration_from_millis(millis: NonZeroU32) -> Duration {
    Duration::from_millis(u64::from(millis.get()))
}

fn whole_millis(duration: Duration) -> ProcessorSettingsResult<u64> {
    u64::try_from(duration.as_millis())
        .change_context(ProcessorSettingsError::StatusValueOutOfRange)
}
