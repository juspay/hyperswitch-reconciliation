use std::collections::{BTreeSet, HashMap};

use common_utils::date_time;
use recon_env::logging;
use time::PrimitiveDateTime;
use tokio::{
    sync::watch,
    task::{self, JoinError, JoinSet},
    time::Instant,
};

use crate::domain::lane_processor::{
    lane_queue::{LaneQueue, LaneTurnOutcome},
    lane_work::{process_pending_input, LaneWork, LaneWorkResult},
    processor_settings::{ProcessorActivity, ProcessorSwitches},
};

pub struct LaneScheduler<Work: LaneWork> {
    work: Work,
    switches: ProcessorSwitches,
    activity: watch::Sender<ProcessorActivity<Work::ProcessorLane>>,
    queue: LaneQueue<Work::ProcessorLane>,
    current_lanes: watch::Sender<BTreeSet<Work::ProcessorLane>>,
    turns: JoinSet<LaneTurnOutcome>,
    lane_of_each_turn: HashMap<task::Id, Work::ProcessorLane>,
    last_discovery_at: Option<Instant>,
    last_discovery_time: Option<PrimitiveDateTime>,
    lane_shape_change_count_at_last_discovery: u64,
    switches_closed: bool,
}

impl<Work: LaneWork> LaneScheduler<Work> {
    pub fn new(
        work: Work,
        switches: ProcessorSwitches,
        activity: watch::Sender<ProcessorActivity<Work::ProcessorLane>>,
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
            lane_shape_change_count_at_last_discovery: 0,
            switches_closed: false,
        }
    }

    pub async fn run_while_lanes_are_enabled(mut self) {
        while self.switches.lanes_are_enabled() && !self.switches_closed {
            self.record_turns_that_have_finished();
            self.discover_lanes_if_due().await;
            self.start_turns_for_waiting_lanes();
            self.publish_activity();
            self.wait_until_something_changes().await;
        }
        self.let_started_turns_finish().await;
        self.activity.send_replace(ProcessorActivity::default());
    }

    fn publish_activity(&self) {
        self.activity.send_replace(ProcessorActivity {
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
        self.lane_shape_change_count_at_last_discovery = self.switches.lane_shape_change_count();

        let processor_type = Work::PROCESSOR_TYPE;

        match self.work.lanes_with_pending_inputs().await {
            Ok(discovered_lanes) => {
                let discovered_lane_count = discovered_lanes.len();
                logging::info!(
                    "{processor_type} lane discovery found {discovered_lane_count} lanes with pending inputs"
                );
                self.queue.replace_with_discovered_lanes(discovered_lanes);
                self.current_lanes
                    .send_replace(self.queue.current_lanes().clone());
            }
            Err(error) => {
                logging::error!("{processor_type} lane discovery failed: {error:?}");
            }
        }
    }

    fn is_discovery_due(&self) -> bool {
        let Some(last_discovery_at) = self.last_discovery_at else {
            return true;
        };
        let since_last_discovery = last_discovery_at.elapsed();
        let settings = self.switches.current();

        let lane_shapes_changed_since_last_discovery = self.switches.lane_shape_change_count()
            != self.lane_shape_change_count_at_last_discovery;
        let discovery_is_wanted_early = lane_shapes_changed_since_last_discovery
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
            changed = self.switches.wait_for_settings_or_lane_shape_change() => {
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
                let processor_type = Work::PROCESSOR_TYPE;
                logging::error!(
                    "{processor_type} lane turn stopped unexpectedly: {turn_failure:?}"
                );
                (turn_failure.id(), LaneTurnOutcome::Failed)
            }
        };
        if let Some(lane) = self.lane_of_each_turn.remove(&turn_task_id) {
            self.queue.turn_ended(lane, outcome);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InputOutcome {
    Processed,
    NothingPending,
}

async fn take_a_turn<Work: LaneWork>(
    work: Work,
    lane: Work::ProcessorLane,
    switches: ProcessorSwitches,
    current_lanes: watch::Receiver<BTreeSet<Work::ProcessorLane>>,
) -> LaneTurnOutcome {
    let turn_started_at = Instant::now();
    let turn_budget = switches.current().lane_turn_budget;
    let turn_may_continue = || {
        switches.lanes_are_enabled()
            && turn_started_at.elapsed() < turn_budget
            && current_lanes.borrow().contains(&lane)
    };

    while turn_may_continue() {
        match process_oldest_pending_input_of_lane(&work, &lane).await {
            Ok(InputOutcome::Processed) => {}
            Ok(InputOutcome::NothingPending) => return LaneTurnOutcome::NothingLeftPending,
            Err(error) => {
                let processor_type = Work::PROCESSOR_TYPE;
                logging::error!("{processor_type} lane turn ended early for {lane:?}: {error:?}");
                return LaneTurnOutcome::Failed;
            }
        }
    }

    LaneTurnOutcome::MoreInputsPending
}

async fn process_oldest_pending_input_of_lane<Work: LaneWork>(
    work: &Work,
    lane: &Work::ProcessorLane,
) -> LaneWorkResult<InputOutcome> {
    let Some(pending_input) = work.find_oldest_pending_input_of_lane(lane).await? else {
        return Ok(InputOutcome::NothingPending);
    };

    process_pending_input(work, pending_input).await?;

    Ok(InputOutcome::Processed)
}
