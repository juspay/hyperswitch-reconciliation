//! Runs the lanes that have pending inputs, several at a time.
//!
//! The scheduler discovers lanes with pending inputs, gives each a turn, and runs at
//! most `max_active_lanes` turns at once. During a turn a lane processes its own inputs
//! one after another, so a lane never has two inputs in flight.

use std::collections::{BTreeSet, HashMap};

use common_utils::date_time;
use recon_env::logging;
use time::PrimitiveDateTime;
use tokio::{
    sync::watch,
    task::{self, JoinError, JoinSet},
    time::Instant,
};

use crate::domain::recon_engine::{
    lane_queue::{LaneQueue, LaneTurnOutcome},
    lane_work::{InputOutcome, StagingEntryLaneWork},
    lanes::Lane,
    processor_settings::{ProcessorSwitches, ReconProcessorActivity},
};

pub struct LaneScheduler {
    work: StagingEntryLaneWork,
    switches: ProcessorSwitches,
    activity: watch::Sender<ReconProcessorActivity>,
    queue: LaneQueue,
    current_lanes: watch::Sender<BTreeSet<Lane>>,
    turns: JoinSet<LaneTurnOutcome>,
    lane_of_each_turn: HashMap<task::Id, Lane>,
    last_discovery_at: Option<Instant>,
    last_discovery_time: Option<PrimitiveDateTime>,
    rule_change_count_at_last_discovery: u64,
    switches_closed: bool,
}

impl LaneScheduler {
    pub fn new(
        work: StagingEntryLaneWork,
        switches: ProcessorSwitches,
        activity: watch::Sender<ReconProcessorActivity>,
    ) -> Self {
        Self {
            work,
            switches,
            activity,
            queue: LaneQueue::default(),
            current_lanes: watch::Sender::new(BTreeSet::new()),
            turns: JoinSet::new(),
            lane_of_each_turn: HashMap::new(),
            last_discovery_at: None,
            last_discovery_time: None,
            rule_change_count_at_last_discovery: 0,
            switches_closed: false,
        }
    }

    /// Returns once lane processing is switched off and every started turn has finished.
    pub async fn run_while_lanes_are_enabled(mut self) {
        while self.switches.lanes_are_enabled() && !self.switches_closed {
            self.record_turns_that_have_finished();
            self.discover_lanes_if_due().await;
            self.start_turns_for_waiting_lanes();
            self.publish_activity();
            self.wait_until_something_changes().await;
        }
        self.let_started_turns_finish().await;
        self.activity
            .send_replace(ReconProcessorActivity::default());
    }

    fn publish_activity(&self) {
        self.activity.send_replace(ReconProcessorActivity {
            lanes_being_worked: self.queue.lanes_taking_a_turn().to_vec(),
            lanes_waiting: self.queue.waiting_count(),
            last_discovery_at: self.last_discovery_time,
        });
    }

    async fn discover_lanes_if_due(&mut self) {
        if !self.is_discovery_due() {
            return;
        }
        self.last_discovery_at = Some(Instant::now());
        self.last_discovery_time = Some(date_time::now());
        self.rule_change_count_at_last_discovery = self.switches.rule_change_count();

        match self.work.lanes_with_pending_inputs().await {
            Ok(discovered_lanes) => {
                self.queue.replace_with_discovered_lanes(discovered_lanes);
                self.current_lanes
                    .send_replace(self.queue.current_lanes().clone());
            }
            Err(error) => logging::error!("Lane discovery failed: {:?}", error),
        }
    }

    fn is_discovery_due(&self) -> bool {
        let Some(last_discovery_at) = self.last_discovery_at else {
            return true;
        };
        let since_last_discovery = last_discovery_at.elapsed();
        let settings = self.switches.current();

        let rules_changed_since_last_discovery =
            self.switches.rule_change_count() != self.rule_change_count_at_last_discovery;
        let discovery_is_wanted_early = rules_changed_since_last_discovery
            || self
                .queue
                .has_a_free_slot_and_nothing_waiting(settings.max_active_lanes);

        since_last_discovery >= settings.discovery_interval
            || (discovery_is_wanted_early && since_last_discovery >= settings.min_discovery_gap)
    }

    fn start_turns_for_waiting_lanes(&mut self) {
        let max_active_lanes = self.switches.current().max_active_lanes;

        while let Some(lane) = self.queue.start_next_turn(max_active_lanes) {
            let turn = take_a_turn(
                self.work.clone(),
                lane.clone(),
                self.switches.clone(),
                self.current_lanes.subscribe(),
            );
            let turn_task = self.turns.spawn(turn);
            self.lane_of_each_turn.insert(turn_task.id(), lane);
        }
    }

    async fn wait_until_something_changes(&mut self) {
        let min_discovery_gap = self.switches.current().min_discovery_gap;

        tokio::select! {
            Some(finished_turn) = self.turns.join_next_with_id() => {
                self.record_finished_turn(finished_turn);
            }
            changed = self.switches.wait_for_settings_or_rule_change() => {
                self.switches_closed = changed.is_err();
            }
            () = tokio::time::sleep(min_discovery_gap) => {}
        }
    }

    fn record_turns_that_have_finished(&mut self) {
        while let Some(finished_turn) = self.turns.try_join_next_with_id() {
            self.record_finished_turn(finished_turn);
        }
    }

    async fn let_started_turns_finish(&mut self) {
        while let Some(finished_turn) = self.turns.join_next_with_id().await {
            self.record_finished_turn(finished_turn);
        }
    }

    fn record_finished_turn(
        &mut self,
        finished_turn: Result<(task::Id, LaneTurnOutcome), JoinError>,
    ) {
        let (turn_task_id, outcome) = match finished_turn {
            Ok(finished) => finished,
            Err(turn_failure) => {
                logging::error!("A lane turn stopped unexpectedly: {:?}", turn_failure);
                // Dropped like a turn whose input failed, so that the next discovery
                // brings the lane back instead of it restarting at once.
                (turn_failure.id(), LaneTurnOutcome::NothingLeftPending)
            }
        };
        if let Some(lane) = self.lane_of_each_turn.remove(&turn_task_id) {
            self.queue.turn_ended(lane, outcome);
        }
    }
}

/// A turn ends between two inputs, never during one. It ends early when lane processing
/// is switched off, when its budget is used up, or when the lane is no longer current
/// because its rules changed.
async fn take_a_turn(
    work: StagingEntryLaneWork,
    lane: Lane,
    switches: ProcessorSwitches,
    current_lanes: watch::Receiver<BTreeSet<Lane>>,
) -> LaneTurnOutcome {
    let turn_started_at = Instant::now();
    let turn_budget = switches.current().lane_turn_budget;
    let turn_may_continue = || {
        switches.lanes_are_enabled()
            && turn_started_at.elapsed() < turn_budget
            && current_lanes.borrow().contains(&lane)
    };

    while turn_may_continue() {
        match work.process_oldest_pending_input(&lane).await {
            Ok(InputOutcome::Processed) => {}
            Ok(InputOutcome::NothingPending) => return LaneTurnOutcome::NothingLeftPending,
            Err(error) => {
                logging::error!("Lane turn ended early for {:?}: {:?}", lane, error);
                // The lane is dropped here and found again by the next discovery, which
                // spaces out retries of an input that keeps failing.
                return LaneTurnOutcome::NothingLeftPending;
            }
        }
    }

    LaneTurnOutcome::MoreInputsPending
}
