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
        }
    }
}

/// What the lane scheduler is doing, as of its last step. Empty in global mode.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReconProcessorActivity {
    pub lanes_being_worked: Vec<Lane>,
    pub lanes_waiting: usize,
    pub last_discovery_at: Option<PrimitiveDateTime>,
}

/// How the rest of the application reaches the background processor.
#[derive(Clone)]
pub struct ReconProcessorHandle {
    settings: watch::Sender<ReconProcessorSettings>,
    rule_changes: watch::Sender<u64>,
    activity: watch::Receiver<ReconProcessorActivity>,
}

impl ReconProcessorHandle {
    pub fn settings(&self) -> ReconProcessorSettings {
        *self.settings.borrow()
    }

    pub fn update_settings(&self, update: impl FnOnce(&mut ReconProcessorSettings)) {
        self.settings.send_modify(update);
    }

    pub fn activity(&self) -> ReconProcessorActivity {
        self.activity.borrow().clone()
    }

    /// The processor task holds the other end of the settings for as long as it lives.
    pub fn processor_is_alive(&self) -> bool {
        self.settings.receiver_count() > 0
    }

    /// Lets the lane scheduler rediscover lanes right away after a rule was created or
    /// updated, and not only at its next discovery interval.
    pub fn note_rule_change(&self) {
        self.rule_changes.send_modify(|rule_change_count| {
            *rule_change_count = rule_change_count.wrapping_add(1)
        });
    }
}

/// The handle for the application, with the processor's ends of the same channels.
pub fn recon_processor_channels() -> (
    ReconProcessorHandle,
    ProcessorSwitches,
    watch::Sender<ReconProcessorActivity>,
) {
    let (settings, settings_receiver) = watch::channel(ReconProcessorSettings::default());
    let (rule_changes, rule_changes_receiver) = watch::channel(0);
    let (activity, activity_receiver) = watch::channel(ReconProcessorActivity::default());

    let handle = ReconProcessorHandle {
        settings,
        rule_changes,
        activity: activity_receiver,
    };
    let switches = ProcessorSwitches {
        settings: settings_receiver,
        rule_changes: rule_changes_receiver,
    };

    (handle, switches, activity)
}

/// The processor's view of its settings and of rule changes, both of which change
/// while it runs.
#[derive(Clone)]
pub struct ProcessorSwitches {
    settings: watch::Receiver<ReconProcessorSettings>,
    rule_changes: watch::Receiver<u64>,
}

impl ProcessorSwitches {
    pub fn current(&self) -> ReconProcessorSettings {
        *self.settings.borrow()
    }

    pub fn is_running(&self) -> bool {
        self.current().status == ReconProcessorStatus::Running
    }

    pub fn lanes_are_enabled(&self) -> bool {
        self.is_running() && self.current().processing_mode == ReconProcessingMode::Lanes
    }

    pub fn rule_change_count(&self) -> u64 {
        *self.rule_changes.borrow()
    }

    /// Fails once the settings can no longer change, which only happens at shutdown.
    pub async fn wait_for_settings_change(&mut self) -> Result<(), watch::error::RecvError> {
        self.settings.changed().await
    }

    pub async fn wait_for_settings_or_rule_change(
        &mut self,
    ) -> Result<(), watch::error::RecvError> {
        tokio::select! {
            changed = self.settings.changed() => changed,
            changed = self.rule_changes.changed() => changed,
        }
    }
}
