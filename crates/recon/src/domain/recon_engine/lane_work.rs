//! Lane work backed by pending staging entries.

use std::collections::{BTreeMap, BTreeSet};

use diesel_models::staging_entry::StagingEntry;
use error_stack::{Report, ResultExt};
use thiserror::Error;

use crate::{
    domain::recon_engine::{
        lanes::{load_profile_lane_plan, Lane, LaneKey, LaneRole, ProfileLanePlan},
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
        let oldest_entry_of_each_key = futures::future::try_join_all(lane.keys.iter().map(|key| {
            self.state
                .store
                .find_oldest_pending_staging_entry(&key.account_id, key.role.into())
        }))
        .await
        .change_context(LaneWorkError::InputLookup)?;

        Ok(oldest_entry_of_each_key
            .into_iter()
            .flatten()
            .min_by_key(|entry| entry.created_at))
    }

    pub async fn lanes_with_pending_inputs(&self) -> LaneWorkResult<Vec<Lane>> {
        let accounts = self
            .state
            .store
            .list_accounts_with_pending_staging_entries()
            .await
            .change_context(LaneWorkError::Discovery)?;

        let mut account_ids_by_profile: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for account in accounts {
            account_ids_by_profile
                .entry(account.profile_id)
                .or_default()
                .push(account.account_id);
        }

        let pending_lanes_of_each_profile =
            futures::future::try_join_all(account_ids_by_profile.iter().map(
                |(profile_id, account_ids)| self.pending_lanes_of_profile(profile_id, account_ids),
            ))
            .await?;

        Ok(pending_lanes_of_each_profile
            .into_iter()
            .flatten()
            .collect())
    }

    async fn pending_lanes_of_profile(
        &self,
        profile_id: &str,
        account_ids: &[String],
    ) -> LaneWorkResult<BTreeSet<Lane>> {
        let lane_plan = load_profile_lane_plan(&self.state.store, profile_id)
            .await
            .change_context(LaneWorkError::Discovery)?;

        Ok(lanes_covering_accounts(&lane_plan, account_ids))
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

/// The lanes that inputs on these accounts belong to. An account's inputs can arrive in
/// either role, so both are considered; a role no rule covers becomes a lane of its own.
pub fn lanes_covering_accounts(
    lane_plan: &ProfileLanePlan,
    account_ids: &[String],
) -> BTreeSet<Lane> {
    let mut pending_lanes = BTreeSet::new();

    for account_id in account_ids {
        for role in LaneRole::ALL {
            let lane = match lane_plan.lane_for(account_id, role) {
                Some(configured_lane) => configured_lane.clone(),
                None => Lane {
                    keys: BTreeSet::from([LaneKey::new(account_id.clone(), role)]),
                },
            };

            pending_lanes.insert(lane);
        }
    }

    pending_lanes
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn accounts_of_one_lane_yield_that_lane_once_plus_their_uncovered_roles() {
        let lanes =
            lanes_covering_accounts(&plan_with_one_lane(), &["A".to_string(), "B".to_string()]);

        let configured_lane = pending_lane(&[
            ("A", LaneRole::Source),
            ("B", LaneRole::Target),
            ("C", LaneRole::Target),
        ]);
        assert_eq!(
            lanes,
            BTreeSet::from([
                configured_lane,
                pending_lane(&[("A", LaneRole::Target)]),
                pending_lane(&[("B", LaneRole::Source)]),
            ])
        );
    }

    #[test]
    fn an_account_no_rule_covers_yields_one_lane_per_role() {
        let lanes = lanes_covering_accounts(&plan_with_one_lane(), &["Z".to_string()]);

        assert_eq!(
            lanes,
            BTreeSet::from([
                pending_lane(&[("Z", LaneRole::Source)]),
                pending_lane(&[("Z", LaneRole::Target)]),
            ])
        );
    }
}
