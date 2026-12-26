use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use diesel_models::staging_entry::StagingEntry;
use error_stack::ResultExt;

use crate::{
    domain::{
        lane_processor::lane_work::{LaneWork, LaneWorkError, LaneWorkResult, ProcessorType},
        recon_engine::{
            lanes::{load_lane_plans, ProfileLanePlan, ReconLane, ReconLaneKey},
            process_staging_entry_core_v2,
        },
    },
    routes::AppState,
};

#[derive(Clone)]
pub struct StagingEntryLaneWork {
    state: AppState,
}

impl StagingEntryLaneWork {
    pub fn new(state: AppState) -> Self {
        Self { state }
    }
}

#[async_trait]
impl LaneWork for StagingEntryLaneWork {
    type ProcessorLane = ReconLane;
    type PendingInput = StagingEntry;

    const PROCESSOR_TYPE: ProcessorType = ProcessorType::Recon;

    fn pending_input_id(staging_entry: &StagingEntry) -> &str {
        &staging_entry.id
    }

    async fn lanes_with_pending_inputs(&self) -> LaneWorkResult<Vec<ReconLane>> {
        let pending_keys = self
            .state
            .store
            .list_pending_staging_entry_keys()
            .await
            .change_context(LaneWorkError::Discovery)?;

        let mut pending_keys_of_each_profile: BTreeMap<String, Vec<ReconLaneKey>> = BTreeMap::new();
        for pending_key in pending_keys {
            pending_keys_of_each_profile
                .entry(pending_key.profile_id)
                .or_default()
                .push(ReconLaneKey::new(
                    pending_key.account_id,
                    pending_key.processing_mode,
                ));
        }

        let profile_ids = pending_keys_of_each_profile.keys().cloned().collect();
        let mut lane_plans = load_lane_plans(&self.state.store, profile_ids)
            .await
            .change_context(LaneWorkError::Discovery)?;

        let mut pending_lanes = BTreeSet::new();
        for (profile_id, pending_keys) in pending_keys_of_each_profile {
            let lane_plan = lane_plans.remove(&profile_id).unwrap_or_default();
            pending_lanes.extend(lanes_covering_keys(&lane_plan, pending_keys));
        }

        Ok(pending_lanes.into_iter().collect())
    }

    async fn find_oldest_pending_input_of_lane(
        &self,
        lane: &ReconLane,
    ) -> LaneWorkResult<Option<StagingEntry>> {
        let accounts_and_modes: Vec<_> = lane
            .keys
            .iter()
            .map(|key| (key.account_id.as_str(), key.role.into()))
            .collect();

        self.state
            .store
            .find_oldest_pending_staging_entry_among(&accounts_and_modes)
            .await
            .change_context(LaneWorkError::InputLookup)
    }

    async fn find_oldest_pending_input_of_any_lane(&self) -> LaneWorkResult<Option<StagingEntry>> {
        self.state
            .store
            .find_oldest_pending()
            .await
            .change_context(LaneWorkError::InputLookup)
    }

    async fn process_input(&self, staging_entry: StagingEntry) -> LaneWorkResult<()> {
        Box::pin(process_staging_entry_core_v2(
            &self.state,
            staging_entry,
            true,
        ))
        .await
        .change_context(LaneWorkError::Processing)?;

        Ok(())
    }
}

pub fn lanes_covering_keys(
    lane_plan: &ProfileLanePlan,
    pending_keys: Vec<ReconLaneKey>,
) -> BTreeSet<ReconLane> {
    pending_keys
        .into_iter()
        .map(|key| match lane_plan.lane_for(&key) {
            Some(configured_lane) => configured_lane.clone(),
            None => ReconLane {
                keys: BTreeSet::from([key]),
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::recon_engine::lanes::LaneRole;

    fn pending_lane(keys: &[(&str, LaneRole)]) -> ReconLane {
        ReconLane {
            keys: keys
                .iter()
                .map(|(account_id, role)| ReconLaneKey::new(*account_id, *role))
                .collect(),
        }
    }

    fn plan_with_one_lane() -> ProfileLanePlan {
        ProfileLanePlan::build([
            ("r1".to_string(), ReconLaneKey::new("A", LaneRole::Source)),
            ("r1".to_string(), ReconLaneKey::new("B", LaneRole::Target)),
            ("r2".to_string(), ReconLaneKey::new("A", LaneRole::Source)),
            ("r2".to_string(), ReconLaneKey::new("C", LaneRole::Target)),
        ])
    }

    #[test]
    fn pending_keys_of_one_lane_yield_that_lane_once() {
        let pending_keys = vec![
            ReconLaneKey::new("A", LaneRole::Source),
            ReconLaneKey::new("B", LaneRole::Target),
        ];

        let lanes = lanes_covering_keys(&plan_with_one_lane(), pending_keys);

        let configured_lane = pending_lane(&[
            ("A", LaneRole::Source),
            ("B", LaneRole::Target),
            ("C", LaneRole::Target),
        ]);
        assert_eq!(lanes, BTreeSet::from([configured_lane]));
    }

    #[test]
    fn a_pending_key_no_rule_covers_is_a_lane_of_its_own() {
        let pending_keys = vec![
            ReconLaneKey::new("A", LaneRole::Target),
            ReconLaneKey::new("Z", LaneRole::Source),
        ];

        let lanes = lanes_covering_keys(&plan_with_one_lane(), pending_keys);

        assert_eq!(
            lanes,
            BTreeSet::from([
                pending_lane(&[("A", LaneRole::Target)]),
                pending_lane(&[("Z", LaneRole::Source)]),
            ])
        );
    }
}
