//! Lane work backed by pending staging entries.

use std::collections::{BTreeMap, BTreeSet};

use diesel_models::staging_entry::StagingEntry;
use error_stack::{Report, ResultExt};
use thiserror::Error;

use crate::{
    domain::recon_engine::{
        lanes::{load_lane_plans, Lane, LaneKey, ProfileLanePlan},
        process_staging_entry_core_v2,
    },
    routes::AppState,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputOutcome {
    Processed,
    NothingPending,
}

#[derive(Debug, Error)]
pub enum LaneWorkError {
    #[error("Failed to find the lanes with pending inputs")]
    Discovery,
    #[error("Failed to find the oldest pending input of a lane")]
    InputLookup,
    #[error("Failed to process a pending input")]
    Processing,
}

pub type LaneWorkResult<T> = Result<T, Report<LaneWorkError>>;

#[derive(Clone)]
pub struct StagingEntryLaneWork {
    state: AppState,
}

impl StagingEntryLaneWork {
    pub fn new(state: AppState) -> Self {
        Self { state }
    }

    async fn find_oldest_pending_entry(&self, lane: &Lane) -> LaneWorkResult<Option<StagingEntry>> {
        let accounts_and_modes: Vec<_> = lane
            .keys
            .iter()
            .map(|key| (key.account_id.clone(), key.role.into()))
            .collect();

        self.state
            .store
            .find_oldest_pending_staging_entry_among(&accounts_and_modes)
            .await
            .change_context(LaneWorkError::InputLookup)
    }

    pub async fn lanes_with_pending_inputs(&self) -> LaneWorkResult<Vec<Lane>> {
        let pending_keys = self
            .state
            .store
            .list_pending_staging_entry_keys()
            .await
            .change_context(LaneWorkError::Discovery)?;

        let mut pending_keys_of_each_profile: BTreeMap<String, Vec<LaneKey>> = BTreeMap::new();
        for pending_key in pending_keys {
            pending_keys_of_each_profile
                .entry(pending_key.profile_id)
                .or_default()
                .push(LaneKey::new(
                    pending_key.account_id,
                    pending_key.processing_mode,
                ));
        }

        let profile_ids = pending_keys_of_each_profile.keys().cloned().collect();
        let lane_plans = load_lane_plans(&self.state.store, profile_ids)
            .await
            .change_context(LaneWorkError::Discovery)?;

        let mut pending_lanes = BTreeSet::new();
        for (profile_id, pending_keys) in &pending_keys_of_each_profile {
            let lane_plan = lane_plans.get(profile_id).cloned().unwrap_or_default();
            pending_lanes.extend(lanes_covering_keys(&lane_plan, pending_keys));
        }

        Ok(pending_lanes.into_iter().collect())
    }

    pub async fn process_oldest_pending_input(&self, lane: &Lane) -> LaneWorkResult<InputOutcome> {
        let Some(staging_entry) = self.find_oldest_pending_entry(lane).await? else {
            return Ok(InputOutcome::NothingPending);
        };

        Box::pin(process_staging_entry_core_v2(
            &self.state,
            staging_entry,
            true,
        ))
        .await
        .change_context(LaneWorkError::Processing)?;

        Ok(InputOutcome::Processed)
    }
}

/// The lanes that the pending keys belong to. A key no rule covers is a lane of its own.
pub fn lanes_covering_keys(
    lane_plan: &ProfileLanePlan,
    pending_keys: &[LaneKey],
) -> BTreeSet<Lane> {
    pending_keys
        .iter()
        .map(|key| match lane_plan.lane_for(&key.account_id, key.role) {
            Some(configured_lane) => configured_lane.clone(),
            None => Lane {
                keys: BTreeSet::from([key.clone()]),
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::recon_engine::lanes::LaneRole;

    fn pending_lane(keys: &[(&str, LaneRole)]) -> Lane {
        Lane {
            keys: keys
                .iter()
                .map(|(account_id, role)| LaneKey::new(*account_id, *role))
                .collect(),
        }
    }

    /// Rules `A → B` and `A → C`: one lane holding A as source, B and C as targets.
    fn plan_with_one_lane() -> ProfileLanePlan {
        ProfileLanePlan::build([
            ("r1".to_string(), LaneKey::new("A", LaneRole::Source)),
            ("r1".to_string(), LaneKey::new("B", LaneRole::Target)),
            ("r2".to_string(), LaneKey::new("A", LaneRole::Source)),
            ("r2".to_string(), LaneKey::new("C", LaneRole::Target)),
        ])
    }

    #[test]
    fn pending_keys_of_one_lane_yield_that_lane_once() {
        let pending_keys = [
            LaneKey::new("A", LaneRole::Source),
            LaneKey::new("B", LaneRole::Target),
        ];

        let lanes = lanes_covering_keys(&plan_with_one_lane(), &pending_keys);

        let configured_lane = pending_lane(&[
            ("A", LaneRole::Source),
            ("B", LaneRole::Target),
            ("C", LaneRole::Target),
        ]);
        assert_eq!(lanes, BTreeSet::from([configured_lane]));
    }

    #[test]
    fn a_pending_key_no_rule_covers_is_a_lane_of_its_own() {
        let pending_keys = [
            LaneKey::new("A", LaneRole::Target),
            LaneKey::new("Z", LaneRole::Source),
        ];

        let lanes = lanes_covering_keys(&plan_with_one_lane(), &pending_keys);

        assert_eq!(
            lanes,
            BTreeSet::from([
                pending_lane(&[("A", LaneRole::Target)]),
                pending_lane(&[("Z", LaneRole::Source)]),
            ])
        );
    }
}
