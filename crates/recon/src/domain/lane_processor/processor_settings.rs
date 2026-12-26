use std::time::Duration;

use common_enums::ProcessorMode;
use error_stack::Report;
use thiserror::Error;
use time::PrimitiveDateTime;
use tokio::sync::watch;

pub const MAX_ACTIVE_LANES: u16 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessorStatus {
    Running,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessorSettings {
    pub status: ProcessorStatus,
    pub processing_mode: ProcessorMode,
    /// Lanes mode: how many lanes are worked at the same time.
    pub max_active_lanes: usize,
    /// Global mode: pause after finding nothing pending, or after failing to look.
    pub idle_poll_interval: Duration,
    /// Lanes mode: lanes that newly have pending inputs are noticed at least this often.
    pub discovery_interval: Duration,
    /// Lanes mode: shortest pause between discoveries when a slot is free and no lane
    /// is waiting.
    pub min_discovery_gap: Duration,
    /// Lanes mode: how long a lane works before it lets a waiting lane have its slot.
    pub lane_turn_budget: Duration,
}

impl Default for ProcessorSettings {
    fn default() -> Self {
        Self {
            status: ProcessorStatus::Stopped,
            processing_mode: ProcessorMode::Global,
            max_active_lanes: 1,
            idle_poll_interval: Duration::from_secs(5),
            discovery_interval: Duration::from_secs(5),
            min_discovery_gap: Duration::from_secs(1),
            lane_turn_budget: Duration::from_secs(5),
        }
    }
}

#[derive(Debug, Error)]
pub enum ProcessorSettingsError {
    #[error("The processor task is not alive")]
    ProcessorNotAlive,
    #[error("max_active_lanes cannot be more than {}", MAX_ACTIVE_LANES)]
    TooManyActiveLanes,
    #[error("A processor value does not fit the status response")]
    StatusValueOutOfRange,
}

pub type ProcessorSettingsResult<T> = Result<T, Report<ProcessorSettingsError>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessorActivity<ProcessorLane> {
    pub lanes_being_worked: Vec<ProcessorLane>,
    pub lanes_waiting: usize,
    pub last_discovery_at: Option<PrimitiveDateTime>,
}

impl<ProcessorLane> Default for ProcessorActivity<ProcessorLane> {
    fn default() -> Self {
        Self {
            lanes_being_worked: Vec::new(),
            lanes_waiting: 0,
            last_discovery_at: None,
        }
    }
}

#[derive(Clone)]
pub struct ProcessorHandle<ProcessorLane> {
    settings: watch::Sender<ProcessorSettings>,
    lane_shape_changes: watch::Sender<u64>,
    activity: watch::Receiver<ProcessorActivity<ProcessorLane>>,
}

impl<ProcessorLane: Clone> ProcessorHandle<ProcessorLane> {
    pub fn settings(&self) -> ProcessorSettings {
        *self.settings.borrow()
    }

    pub fn update_settings(&self, update: impl FnOnce(&mut ProcessorSettings)) {
        self.settings.send_modify(update);
    }

    pub fn activity(&self) -> ProcessorActivity<ProcessorLane> {
        self.activity.borrow().clone()
    }

    pub fn processor_is_alive(&self) -> bool {
        self.settings.receiver_count() > 0
    }

    pub fn note_lane_shape_change(&self) {
        self.lane_shape_changes
            .send_modify(|lane_shape_change_count| {
                *lane_shape_change_count = lane_shape_change_count.wrapping_add(1)
            });
    }
}

pub fn processor_channels<ProcessorLane>() -> (
    ProcessorHandle<ProcessorLane>,
    ProcessorSwitches,
    watch::Sender<ProcessorActivity<ProcessorLane>>,
) {
    let (settings, settings_receiver) = watch::channel(ProcessorSettings::default());
    let (lane_shape_changes, lane_shape_changes_receiver) = watch::channel(0);
    let (activity, activity_receiver) = watch::channel(ProcessorActivity::default());

    let handle = ProcessorHandle {
        settings,
        lane_shape_changes,
        activity: activity_receiver,
    };
    let switches = ProcessorSwitches {
        settings: settings_receiver,
        lane_shape_changes: lane_shape_changes_receiver,
    };

    (handle, switches, activity)
}

#[derive(Clone)]
pub struct ProcessorSwitches {
    settings: watch::Receiver<ProcessorSettings>,
    lane_shape_changes: watch::Receiver<u64>,
}

impl ProcessorSwitches {
    pub fn current(&self) -> ProcessorSettings {
        *self.settings.borrow()
    }

    pub fn is_running(&self) -> bool {
        self.current().status == ProcessorStatus::Running
    }

    pub fn lanes_are_enabled(&self) -> bool {
        self.is_running() && self.current().processing_mode == ProcessorMode::Lanes
    }

    pub fn lane_shape_change_count(&self) -> u64 {
        *self.lane_shape_changes.borrow()
    }

    pub async fn wait_for_settings_change(&mut self) -> Result<(), watch::error::RecvError> {
        self.settings.changed().await
    }

    pub async fn wait_for_settings_or_lane_shape_change(
        &mut self,
    ) -> Result<(), watch::error::RecvError> {
        tokio::select! {
            changed = self.settings.changed() => changed,
            changed = self.lane_shape_changes.changed() => changed,
        }
    }
}
