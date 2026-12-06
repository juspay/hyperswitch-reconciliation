//! Reconciliation lanes: which pending inputs must run one at a time, and which may
//! run side by side.
//!
//! An input is identified for routing by its account and the role that account plays
//! for it (a [`LaneKey`]): source for Transaction inputs, target for Confirmation inputs. Two inputs must be serialized when they can reach the same rule,
//! because that rule's transactions and expectations are the data they share. So every
//! rule ties all of its keys together, and a lane is a connected group of keys. Keys in
//! one lane are processed sequentially; different lanes are independent.
//!
//! * Rules sharing an account in the same role share a lane, whatever their triggers or
//!   priorities are.
//! * The same account in the other role is a different key, so `A → B` and
//!   `B → C` (or `B → A`) are separate lanes. They still share account balance rows,
//!   which is safe because balances are flushed once per commit in a fixed order.
//! * Lanes are built from `recon_rule_account`, the index rule resolution uses to find
//!   the rules an input can reach. It is assumed to be in sync with each rule's strategy.
//! * Every rule of the profile is included, active or not, because rule resolution does
//!   not filter on `is_active`.
//!
//! This module only computes the partitioning. Nothing here reads staging entries,
//! schedules work, or runs anything concurrently.

use std::collections::{BTreeMap, BTreeSet};

use common_enums::{ReconRuleAccountType, StagingEntryProcessingMode};
use diesel_models::StorageResult;
use storage_impl::{
    recon_rule::ReconRuleReadInterface, recon_rule_account::ReconRuleAccountReadInterface, Store,
};

/// The role an account plays for an input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LaneRole {
    /// The account is a rule's source: it receives Transaction inputs.
    Source,
    /// The account is a rule's target: it receives Confirmation inputs.
    Target,
}

impl From<StagingEntryProcessingMode> for LaneRole {
    fn from(processing_mode: StagingEntryProcessingMode) -> Self {
        match processing_mode {
            StagingEntryProcessingMode::Transaction => Self::Source,
            StagingEntryProcessingMode::Confirmation => Self::Target,
        }
    }
}

impl From<ReconRuleAccountType> for LaneRole {
    fn from(account_type: ReconRuleAccountType) -> Self {
        match account_type {
            ReconRuleAccountType::Source => Self::Source,
            ReconRuleAccountType::Target => Self::Target,
        }
    }
}

/// What routes an input to a lane: its account and the role the account plays for it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LaneKey {
    pub account_id: String,
    pub role: LaneRole,
}

impl LaneKey {
    pub fn new(account_id: impl Into<String>, role: impl Into<LaneRole>) -> Self {
        Self {
            account_id: account_id.into(),
            role: role.into(),
        }
    }
}

/// Position of a lane in its profile's plan. Stable for a given rule configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LaneId(pub usize);

/// A set of keys whose inputs must be processed one at a time, in order. Inputs of
/// different lanes are independent of each other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lane {
    pub id: LaneId,
    pub keys: BTreeSet<LaneKey>,
}

/// The lanes of one profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileLanePlan {
    profile_id: String,
    lanes: Vec<Lane>,
    key_to_lane: BTreeMap<LaneKey, LaneId>,
}

impl ProfileLanePlan {
    /// Group the keys of each rule, merging groups that have a key in common.
    ///
    /// `rule_keys` holds one `(rule_id, key)` pair per rule account mapping. Their order
    /// does not affect the result: lanes are numbered by their smallest key.
    pub fn build(
        profile_id: impl Into<String>,
        rule_keys: impl IntoIterator<Item = (String, LaneKey)>,
    ) -> Self {
        let mut keys_by_rule: BTreeMap<String, BTreeSet<LaneKey>> = BTreeMap::new();
        for (rule_id, key) in rule_keys {
            keys_by_rule.entry(rule_id).or_default().insert(key);
        }

        let lane_keys: Vec<&LaneKey> = keys_by_rule
            .values()
            .flatten()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        let index_of: BTreeMap<&LaneKey, usize> = lane_keys
            .iter()
            .enumerate()
            .map(|(index, key)| (*key, index))
            .collect();

        // Union-find over key positions. A group's root is always its smallest position,
        // so iterating roots in order yields lanes ordered by their smallest key.
        let mut parent: Vec<usize> = (0..lane_keys.len()).collect();
        for rule_keys in keys_by_rule.values() {
            let mut positions = rule_keys
                .iter()
                .filter_map(|key| index_of.get(key).copied());
            if let Some(first) = positions.next() {
                for position in positions {
                    union(&mut parent, first, position);
                }
            }
        }

        let mut keys_by_root: BTreeMap<usize, BTreeSet<LaneKey>> = BTreeMap::new();
        for (position, key) in lane_keys.iter().enumerate() {
            keys_by_root
                .entry(find(&parent, position))
                .or_default()
                .insert((*key).clone());
        }

        let lanes: Vec<Lane> = keys_by_root
            .into_values()
            .enumerate()
            .map(|(index, keys)| Lane {
                id: LaneId(index),
                keys,
            })
            .collect();

        let key_to_lane: BTreeMap<LaneKey, LaneId> = lanes
            .iter()
            .flat_map(|lane| lane.keys.iter().map(|key| (key.clone(), lane.id)))
            .collect();

        Self {
            profile_id: profile_id.into(),
            lanes,
            key_to_lane,
        }
    }

    pub fn profile_id(&self) -> &str {
        &self.profile_id
    }

    /// Lanes ordered by [`LaneId`].
    pub fn lanes(&self) -> &[Lane] {
        &self.lanes
    }

    pub fn lane(&self, lane_id: LaneId) -> Option<&Lane> {
        self.lanes.get(lane_id.0)
    }

    /// The lane an input for this account belongs to, or `None` when no rule of the
    /// profile covers it. `role` accepts a staging entry's processing mode directly.
    pub fn lane_for(&self, account_id: &str, role: impl Into<LaneRole>) -> Option<LaneId> {
        self.key_to_lane
            .get(&LaneKey::new(account_id, role))
            .copied()
    }
}

fn find(parent: &[usize], mut node: usize) -> usize {
    while let Some(&next) = parent.get(node) {
        if next == node {
            break;
        }
        node = next;
    }
    node
}

/// Merge two groups, keeping the smaller root so a root is its group's smallest position.
fn union(parent: &mut [usize], a: usize, b: usize) {
    let (root_a, root_b) = (find(parent, a), find(parent, b));
    if root_a == root_b {
        return;
    }
    let (smaller, larger) = (root_a.min(root_b), root_a.max(root_b));
    if let Some(slot) = parent.get_mut(larger) {
        *slot = smaller;
    }
}

/// Build the lane plan of a profile from its rules' account mappings.
pub async fn load_profile_lane_plan(
    store: &Store,
    profile_id: &str,
) -> StorageResult<ProfileLanePlan> {
    let rule_ids: Vec<String> = store
        .list_recon_rules_by_profile_id(profile_id, None)
        .await?
        .into_iter()
        .map(|rule| rule.id)
        .collect();

    if rule_ids.is_empty() {
        return Ok(ProfileLanePlan::build(profile_id, []));
    }

    let rule_accounts = store.list_recon_rule_accounts_by_rule_ids(rule_ids).await?;

    Ok(ProfileLanePlan::build(
        profile_id,
        rule_accounts.into_iter().map(|rule_account| {
            (
                rule_account.rule_id,
                LaneKey::new(rule_account.account_id, rule_account.account_type),
            )
        }),
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use StagingEntryProcessingMode::{Confirmation, Transaction};

    fn txn(account: &str) -> LaneKey {
        LaneKey::new(account, Transaction)
    }

    fn conf(account: &str) -> LaneKey {
        LaneKey::new(account, Confirmation)
    }

    /// Rows for rules written as `(rule_id, source, targets)`.
    fn rows(rules: &[(&str, &str, &[&str])]) -> Vec<(String, LaneKey)> {
        rules
            .iter()
            .flat_map(|(rule_id, source, targets)| {
                std::iter::once((rule_id.to_string(), txn(source))).chain(
                    targets
                        .iter()
                        .map(|target| (rule_id.to_string(), conf(target))),
                )
            })
            .collect()
    }

    fn plan(rules: &[(&str, &str, &[&str])]) -> ProfileLanePlan {
        ProfileLanePlan::build("profile", rows(rules))
    }

    fn lane_of(plan: &ProfileLanePlan, key: &LaneKey) -> LaneId {
        plan.lane_for(&key.account_id, key.role)
            .expect("key has a lane")
    }

    fn set<T: Ord + Clone>(items: &[T]) -> BTreeSet<T> {
        items.iter().cloned().collect()
    }

    #[test]
    fn a_rule_puts_its_source_and_target_in_one_lane() {
        let plan = plan(&[("r1", "A", &["B"])]);

        assert_eq!(plan.lanes().len(), 1);
        assert_eq!(plan.lanes()[0].keys, set(&[txn("A"), conf("B")]));
    }

    #[test]
    fn rules_sharing_a_source_account_share_a_lane() {
        let plan = plan(&[("r1", "A", &["B"]), ("r2", "A", &["C"])]);

        assert_eq!(plan.lanes().len(), 1);
        assert_eq!(plan.lanes()[0].keys, set(&[txn("A"), conf("B"), conf("C")]));
    }

    #[test]
    fn rules_sharing_a_target_account_share_a_lane() {
        let plan = plan(&[("r1", "A", &["B"]), ("r2", "C", &["B"])]);

        assert_eq!(plan.lanes().len(), 1);
        assert_eq!(lane_of(&plan, &txn("A")), lane_of(&plan, &txn("C")));
    }

    #[test]
    fn sharing_is_transitive_across_rules() {
        // r1 and r2 share source A, r2 and r3 share target C, so D joins A's lane.
        let plan = plan(&[
            ("r1", "A", &["B"]),
            ("r2", "A", &["C"]),
            ("r3", "D", &["C"]),
            ("r4", "X", &["Y"]),
        ]);

        assert_eq!(plan.lanes().len(), 2);
        assert_eq!(lane_of(&plan, &txn("D")), lane_of(&plan, &conf("B")));
        assert_ne!(lane_of(&plan, &txn("X")), lane_of(&plan, &txn("A")));
    }

    #[test]
    fn the_same_account_in_the_other_role_does_not_join_lanes() {
        // B receives confirmations for r1 and transactions for r2.
        let plan = plan(&[("r1", "A", &["B"]), ("r2", "B", &["C"])]);

        assert_eq!(plan.lanes().len(), 2);
        assert_ne!(lane_of(&plan, &conf("B")), lane_of(&plan, &txn("B")));
        assert_eq!(lane_of(&plan, &txn("A")), lane_of(&plan, &conf("B")));
        assert_eq!(lane_of(&plan, &txn("B")), lane_of(&plan, &conf("C")));
    }

    #[test]
    fn cyclic_rules_stay_in_separate_lanes() {
        let two_cycle = plan(&[("r1", "A", &["B"]), ("r2", "B", &["A"])]);
        assert_eq!(two_cycle.lanes().len(), 2);
        assert_ne!(
            lane_of(&two_cycle, &txn("A")),
            lane_of(&two_cycle, &conf("A"))
        );

        let ring = plan(&[
            ("r1", "A", &["B"]),
            ("r2", "B", &["C"]),
            ("r3", "C", &["A"]),
        ]);
        assert_eq!(ring.lanes().len(), 3);
    }

    #[test]
    fn a_one_to_many_rule_joins_all_of_its_targets() {
        let plan = plan(&[("r1", "A", &["B", "C", "D"]), ("r2", "E", &["D"])]);

        assert_eq!(plan.lanes().len(), 1);
        assert_eq!(
            plan.lanes()[0].keys,
            set(&[txn("A"), conf("B"), conf("C"), conf("D"), txn("E")])
        );
    }

    #[test]
    fn lookup_distinguishes_roles_and_reports_uncovered_inputs() {
        let plan = plan(&[("r1", "A", &["B"])]);

        assert_eq!(plan.lane_for("A", Transaction), Some(LaneId(0)));
        assert_eq!(plan.lane_for("B", Confirmation), Some(LaneId(0)));
        assert_eq!(plan.lane_for("A", Confirmation), None);
        assert_eq!(plan.lane_for("B", Transaction), None);
        assert_eq!(plan.lane_for("Z", Transaction), None);
    }

    #[test]
    fn lanes_are_numbered_by_smallest_key_whatever_the_row_order() {
        let rules: &[(&str, &str, &[&str])] = &[
            ("r3", "M", &["N"]),
            ("r1", "C", &["D"]),
            ("r2", "A", &["B"]),
            ("r4", "C", &["Z"]),
        ];
        let forward = ProfileLanePlan::build("profile", rows(rules));
        let mut reversed_rows = rows(rules);
        reversed_rows.reverse();
        let reversed = ProfileLanePlan::build("profile", reversed_rows);

        assert_eq!(forward, reversed);
        assert_eq!(lane_of(&forward, &txn("A")), LaneId(0));
        assert_eq!(lane_of(&forward, &txn("C")), LaneId(1));
        assert_eq!(lane_of(&forward, &txn("M")), LaneId(2));
        for (index, lane) in forward.lanes().iter().enumerate() {
            assert_eq!(lane.id, LaneId(index));
            assert_eq!(forward.lane(lane.id), Some(lane));
        }
    }

    #[test]
    fn every_key_belongs_to_exactly_one_lane() {
        let plan = plan(&[
            ("r1", "A", &["B"]),
            ("r2", "B", &["C"]),
            ("r3", "A", &["D"]),
            ("r4", "E", &["F", "G"]),
        ]);

        let keys: Vec<&LaneKey> = plan.lanes().iter().flat_map(|lane| &lane.keys).collect();
        assert_eq!(keys.len(), keys.iter().collect::<BTreeSet<_>>().len());
        assert_eq!(keys.len(), 8);
    }

    #[test]
    fn a_profile_without_rules_has_no_lanes() {
        let plan = ProfileLanePlan::build("profile", []);

        assert_eq!(plan.profile_id(), "profile");
        assert!(plan.lanes().is_empty());
        assert_eq!(plan.lane_for("A", Transaction), None);
    }

    #[test]
    fn processing_modes_and_mapping_types_convert_to_the_same_roles() {
        assert_eq!(LaneRole::from(Transaction), LaneRole::Source);
        assert_eq!(LaneRole::from(Confirmation), LaneRole::Target);
        assert_eq!(
            LaneRole::from(ReconRuleAccountType::Source),
            LaneRole::Source
        );
        assert_eq!(
            LaneRole::from(ReconRuleAccountType::Target),
            LaneRole::Target
        );
    }
}
