use std::collections::{BTreeSet, VecDeque};

use crate::domain::lane_processor::lane::Lane;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneTurnOutcome {
    NothingLeftPending,
    MoreInputsPending,
    Failed,
}

#[derive(Debug)]
pub struct LaneQueue<ProcessorLane> {
    current_lanes: BTreeSet<ProcessorLane>,
    lanes_waiting_for_a_turn: VecDeque<ProcessorLane>,
    lanes_taking_a_turn: Vec<ProcessorLane>,
}

impl<ProcessorLane> Default for LaneQueue<ProcessorLane> {
    fn default() -> Self {
        Self {
            current_lanes: BTreeSet::new(),
            lanes_waiting_for_a_turn: VecDeque::new(),
            lanes_taking_a_turn: Vec::new(),
        }
    }
}

impl<ProcessorLane: Lane> LaneQueue<ProcessorLane> {
    pub fn replace_with_discovered_lanes(&mut self, discovered_lanes: Vec<ProcessorLane>) {
        self.current_lanes = discovered_lanes.into_iter().collect();

        self.lanes_waiting_for_a_turn
            .retain(|waiting_lane| self.current_lanes.contains(waiting_lane));

        let lanes_already_waiting: BTreeSet<&ProcessorLane> =
            self.lanes_waiting_for_a_turn.iter().collect();
        let lanes_to_start_waiting: Vec<ProcessorLane> = self
            .current_lanes
            .iter()
            .filter(|lane| {
                !lanes_already_waiting.contains(lane) && !self.overlaps_a_turn_in_progress(lane)
            })
            .cloned()
            .collect();
        self.lanes_waiting_for_a_turn.extend(lanes_to_start_waiting);
    }

    fn overlaps_a_turn_in_progress(&self, lane: &ProcessorLane) -> bool {
        self.lanes_taking_a_turn
            .iter()
            .any(|lane_taking_a_turn| lane_taking_a_turn.overlaps(lane))
    }

    pub fn current_lanes(&self) -> &BTreeSet<ProcessorLane> {
        &self.current_lanes
    }

    pub fn lanes_taking_a_turn(&self) -> &[ProcessorLane] {
        &self.lanes_taking_a_turn
    }

    pub fn waiting_count(&self) -> usize {
        self.lanes_waiting_for_a_turn.len()
    }

    pub fn start_next_turn(&mut self, max_active_lanes: usize) -> Option<ProcessorLane> {
        if self.lanes_taking_a_turn.len() >= max_active_lanes {
            return None;
        }
        let lane = self.lanes_waiting_for_a_turn.pop_front()?;
        self.lanes_taking_a_turn.push(lane.clone());
        Some(lane)
    }

    pub fn turn_ended(&mut self, lane: ProcessorLane, outcome: LaneTurnOutcome) {
        self.lanes_taking_a_turn
            .retain(|lane_taking_a_turn| lane_taking_a_turn != &lane);
        let lane_is_still_current = self.current_lanes.contains(&lane);
        if outcome == LaneTurnOutcome::MoreInputsPending && lane_is_still_current {
            self.lanes_waiting_for_a_turn.push_back(lane);
        }
    }

    pub fn has_a_free_slot_and_nothing_waiting(&self, max_active_lanes: usize) -> bool {
        self.lanes_waiting_for_a_turn.is_empty()
            && self.lanes_taking_a_turn.len() < max_active_lanes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
    struct LaneOfKeys {
        keys: BTreeSet<&'static str>,
    }

    impl Lane for LaneOfKeys {
        fn overlaps(&self, other_lane: &Self) -> bool {
            !self.keys.is_disjoint(&other_lane.keys)
        }
    }

    fn lane_with_keys(keys: &[&'static str]) -> LaneOfKeys {
        LaneOfKeys {
            keys: keys.iter().copied().collect(),
        }
    }

    fn lane(key: &'static str) -> LaneOfKeys {
        lane_with_keys(&[key])
    }

    fn queue_with(lanes: &[LaneOfKeys]) -> LaneQueue<LaneOfKeys> {
        let mut queue = LaneQueue::default();
        queue.replace_with_discovered_lanes(lanes.to_vec());
        queue
    }

    #[test]
    fn lanes_take_turns_in_the_order_they_were_discovered() {
        let mut queue = queue_with(&[lane("A"), lane("B"), lane("C")]);

        assert_eq!(queue.start_next_turn(3), Some(lane("A")));
        assert_eq!(queue.start_next_turn(3), Some(lane("B")));
        assert_eq!(queue.start_next_turn(3), Some(lane("C")));
        assert_eq!(queue.start_next_turn(3), None);
    }

    #[test]
    fn no_more_turns_start_than_the_limit_allows() {
        let mut queue = queue_with(&[lane("A"), lane("B"), lane("C")]);

        assert_eq!(queue.start_next_turn(2), Some(lane("A")));
        assert_eq!(queue.start_next_turn(2), Some(lane("B")));
        assert_eq!(queue.start_next_turn(2), None);

        queue.turn_ended(lane("A"), LaneTurnOutcome::NothingLeftPending);
        assert_eq!(queue.start_next_turn(2), Some(lane("C")));
    }

    #[test]
    fn lowering_the_limit_starts_nothing_until_enough_turns_end() {
        let mut queue = queue_with(&[lane("A"), lane("B"), lane("C")]);
        queue.start_next_turn(2);
        queue.start_next_turn(2);

        queue.turn_ended(lane("A"), LaneTurnOutcome::NothingLeftPending);
        assert_eq!(queue.start_next_turn(1), None);

        queue.turn_ended(lane("B"), LaneTurnOutcome::NothingLeftPending);
        assert_eq!(queue.start_next_turn(1), Some(lane("C")));
    }

    #[test]
    fn a_lane_with_more_inputs_goes_to_the_back_of_the_queue() {
        let mut queue = queue_with(&[lane("A"), lane("B")]);
        queue.start_next_turn(1);

        queue.turn_ended(lane("A"), LaneTurnOutcome::MoreInputsPending);

        assert_eq!(queue.start_next_turn(1), Some(lane("B")));
        queue.turn_ended(lane("B"), LaneTurnOutcome::NothingLeftPending);
        assert_eq!(queue.start_next_turn(1), Some(lane("A")));
    }

    #[test]
    fn a_lane_with_nothing_left_is_forgotten() {
        let mut queue = queue_with(&[lane("A")]);
        queue.start_next_turn(1);

        queue.turn_ended(lane("A"), LaneTurnOutcome::NothingLeftPending);

        assert_eq!(queue.start_next_turn(1), None);
        assert!(queue.has_a_free_slot_and_nothing_waiting(1));
    }

    #[test]
    fn a_lane_whose_turn_failed_returns_only_with_the_next_discovery() {
        let mut queue = queue_with(&[lane("A")]);
        queue.start_next_turn(1);

        queue.turn_ended(lane("A"), LaneTurnOutcome::Failed);
        assert_eq!(queue.start_next_turn(1), None);

        queue.replace_with_discovered_lanes(vec![lane("A")]);
        assert_eq!(queue.start_next_turn(1), Some(lane("A")));
    }

    #[test]
    fn a_rediscovered_lane_is_not_queued_twice() {
        let mut queue = queue_with(&[lane("A")]);

        queue.replace_with_discovered_lanes(vec![lane("A")]);
        assert_eq!(queue.start_next_turn(2), Some(lane("A")));
        assert_eq!(queue.start_next_turn(2), None);

        queue.replace_with_discovered_lanes(vec![lane("A")]);
        assert_eq!(queue.start_next_turn(2), None);
    }

    #[test]
    fn waiting_lanes_keep_their_place_when_rediscovered_with_new_lanes() {
        let mut queue = queue_with(&[lane("B"), lane("C")]);
        queue.start_next_turn(1);

        queue.replace_with_discovered_lanes(vec![lane("A"), lane("B"), lane("C")]);
        queue.turn_ended(lane("B"), LaneTurnOutcome::NothingLeftPending);

        assert_eq!(queue.start_next_turn(1), Some(lane("C")));
        queue.turn_ended(lane("C"), LaneTurnOutcome::NothingLeftPending);
        assert_eq!(queue.start_next_turn(1), Some(lane("A")));
    }

    #[test]
    fn a_waiting_lane_that_is_no_longer_discovered_is_removed() {
        let mut queue = queue_with(&[lane("A"), lane("B")]);

        queue.replace_with_discovered_lanes(vec![lane("B")]);

        assert_eq!(queue.start_next_turn(2), Some(lane("B")));
        assert_eq!(queue.start_next_turn(2), None);
    }

    #[test]
    fn a_waiting_lane_whose_shape_changed_is_replaced_by_its_new_shape() {
        let lane_after_shape_change = lane_with_keys(&["A", "B"]);
        let mut queue = queue_with(&[lane("A"), lane("B")]);

        queue.replace_with_discovered_lanes(vec![lane_after_shape_change.clone()]);

        assert_eq!(queue.start_next_turn(2), Some(lane_after_shape_change));
        assert_eq!(queue.start_next_turn(2), None);
    }

    #[test]
    fn a_lane_whose_shape_changed_during_its_turn_is_dropped_and_returns_in_its_new_shape() {
        let lane_before_shape_change = lane("A");
        let lane_after_shape_change = lane_with_keys(&["A", "B"]);
        let mut queue = queue_with(std::slice::from_ref(&lane_before_shape_change));
        queue.start_next_turn(2);

        queue.replace_with_discovered_lanes(vec![lane_after_shape_change.clone()]);
        assert!(!queue.current_lanes().contains(&lane_before_shape_change));
        assert_eq!(queue.start_next_turn(2), None);

        queue.turn_ended(lane_before_shape_change, LaneTurnOutcome::MoreInputsPending);
        assert_eq!(queue.start_next_turn(2), None);

        queue.replace_with_discovered_lanes(vec![lane_after_shape_change.clone()]);
        assert_eq!(queue.start_next_turn(2), Some(lane_after_shape_change));
    }

    #[test]
    fn a_free_slot_with_nothing_waiting_is_reported_only_then() {
        let mut queue = LaneQueue::default();
        assert!(queue.has_a_free_slot_and_nothing_waiting(1));

        queue.replace_with_discovered_lanes(vec![lane("A")]);
        assert!(!queue.has_a_free_slot_and_nothing_waiting(1));

        queue.start_next_turn(1);
        assert!(!queue.has_a_free_slot_and_nothing_waiting(1));
        assert!(queue.has_a_free_slot_and_nothing_waiting(2));
    }
}
