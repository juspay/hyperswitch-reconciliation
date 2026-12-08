//! The background processor's settings, changed at runtime through the status API.
//! They live in memory and return to their defaults when the application restarts.

use std::time::Duration;

use common_enums::{ReconProcessingMode, ReconProcessorStatus};
use time::PrimitiveDateTime;
use tokio::sync::watch;

use crate::domain::recon_engine::lanes::Lane;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReconProcessorSettings {
    pub status: ReconProcessorStatus,
    pub processing_mode: ReconProcessingMode,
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
    /// Goes up whenever a rule is created or updated, so that lanes are rediscovered
    /// right away and not only at the next discovery interval.
    pub rule_change_count: u64,
}

impl Default for ReconProcessorSettings {
    fn default() -> Self {
        Self {
            status: ReconProcessorStatus::Stopped,
            processing_mode: ReconProcessingMode::Global,
            max_active_lanes: 1,
            idle_poll_interval: Duration::from_secs(5),
            discovery_interval: Duration::from_secs(5),
            min_discovery_gap: Duration::from_secs(1),
            lane_turn_budget: Duration::from_secs(5),
            rule_change_count: 0,
        }
    }
}

impl ReconProcessorSettings {
    pub fn note_rule_change(&mut self) {
        self.rule_change_count = self.rule_change_count.wrapping_add(1);
    }
}

/// What the lane scheduler is doing, as of its last step. Empty in global mode.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReconProcessorActivity {
    pub lanes_being_worked: Vec<Lane>,
    pub lanes_waiting: usize,
    pub last_discovery_at: Option<PrimitiveDateTime>,
}

/// How the rest of the application reaches the background processor: it writes the
/// settings and reads the activity.
#[derive(Clone)]
pub struct ReconProcessorHandle {
    pub settings: watch::Sender<ReconProcessorSettings>,
    pub activity: watch::Receiver<ReconProcessorActivity>,
}

/// The processor's view of its settings, which change while it runs.
#[derive(Clone)]
pub struct ProcessorSwitches {
    settings: watch::Receiver<ReconProcessorSettings>,
}

impl ProcessorSwitches {
    pub fn new(settings: watch::Receiver<ReconProcessorSettings>) -> Self {
        Self { settings }
    }

    pub fn current(&self) -> ReconProcessorSettings {
        *self.settings.borrow()
    }

    pub fn is_running(&self) -> bool {
        self.current().status == ReconProcessorStatus::Running
    }

    pub fn lanes_are_enabled(&self) -> bool {
        self.is_running() && self.current().processing_mode == ReconProcessingMode::Lanes
    }

    /// Fails once the settings can no longer change, which only happens at shutdown.
    pub async fn wait_for_change(&mut self) -> Result<(), watch::error::RecvError> {
        self.settings.changed().await
    }
}
