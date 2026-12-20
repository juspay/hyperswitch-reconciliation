//! Reconciliation lanes: which pending inputs must wait for each other.
//!
//! Two inputs must be processed one after the other when they can reach the same rule,
//! because that rule's transactions and expectations are the data they share. A lane is
//! a group of such inputs. Inputs of different lanes are independent.
//!
//! Lanes are built from `recon_rule_account`, the index rule resolution uses to find the
//! rules an input can reach. Every rule counts, active or not, because rule resolution
//! does not filter on `is_active`.

use std::collections::{BTreeMap, BTreeSet};

use diesel_models::StorageResult;
use storage_impl::{recon_rule_account::ReconRuleAccountReadInterface, Store};

/// The role an account plays for an input: Transaction inputs arrive on a rule's source
/// account, Confirmation inputs on a rule's target account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LaneRole {
    Source,
    Target,
}

/// What decides an input's lane: its account and the role the account plays for it.
/// The same account in the other role is a different key.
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

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Lane {
    pub keys: BTreeSet<LaneKey>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileLanePlan {
    lanes: Vec<Lane>,
}

impl ProfileLanePlan {
    /// `rule_keys` holds one `(rule_id, key)` pair per rule account mapping, in any order.
    ///
    /// A rule's keys always end up in one lane, and rules that have a key in common end
    /// up in the same lane. Lanes are ordered by their smallest key, so the same
    /// mappings always give the same plan.
    pub fn build(rule_keys: impl IntoIterator<Item = (String, LaneKey)>) -> Self {
        let mut keys_of_each_rule: BTreeMap<String, BTreeSet<LaneKey>> = BTreeMap::new();
        for (rule_id, key) in rule_keys {
            keys_of_each_rule.entry(rule_id).or_default().insert(key);
        }

        let mut key_groups: Vec<BTreeSet<LaneKey>> = Vec::new();
        for keys_of_rule in keys_of_each_rule.into_values() {
            key_groups = merge_rule_into_groups(key_groups, keys_of_rule);
        }
        key_groups.sort();

        Self {
            lanes: key_groups.into_iter().map(|keys| Lane { keys }).collect(),
        }
    }

    pub fn lanes(&self) -> &[Lane] {
        &self.lanes
    }

    /// `None` when no rule of the profile covers this account in this role.
    pub fn lane_for(&self, account_id: &str, role: impl Into<LaneRole>) -> Option<&Lane> {
        let key = LaneKey::new(account_id, role);
        self.lanes.iter().find(|lane| lane.keys.contains(&key))
    }
}

/// Joins the rule's keys with every existing group they touch, leaving the other groups
/// as they were.
fn merge_rule_into_groups(
    key_groups: Vec<BTreeSet<LaneKey>>,
    keys_of_rule: BTreeSet<LaneKey>,
) -> Vec<BTreeSet<LaneKey>> {
    let (groups_sharing_a_key, mut untouched_groups): (Vec<_>, Vec<_>) = key_groups
        .into_iter()
        .partition(|group| !group.is_disjoint(&keys_of_rule));

    let mut merged_group = keys_of_rule;
    for group in groups_sharing_a_key {
        merged_group.extend(group);
    }

    untouched_groups.push(merged_group);
    untouched_groups
}

/// The lane plan of each given profile that has rules, loaded with one query.
pub async fn load_lane_plans(
    store: &Store,
    profile_ids: Vec<String>,
) -> StorageResult<BTreeMap<String, ProfileLanePlan>> {
    let rule_accounts = store
        .list_recon_rule_accounts_by_profile_ids(profile_ids)
        .await?;

    let mut rule_keys_of_each_profile: BTreeMap<String, Vec<(String, LaneKey)>> = BTreeMap::new();
    for (profile_id, rule_account) in rule_accounts {
        rule_keys_of_each_profile
            .entry(profile_id)
            .or_default()
            .push((
                rule_account.rule_id,
                LaneKey::new(rule_account.account_id, rule_account.account_type),
            ));
    }

    Ok(rule_keys_of_each_profile
        .into_iter()
        .map(|(profile_id, rule_keys)| (profile_id, ProfileLanePlan::build(rule_keys)))
        .collect())
}

pub async fn load_profile_lane_plan(
    store: &Store,
    profile_id: &str,
) -> StorageResult<ProfileLanePlan> {
    let mut lane_plans = load_lane_plans(store, vec![profile_id.to_string()]).await?;

    Ok(lane_plans.remove(profile_id).unwrap_or_default())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use common_enums::{
        ReconRuleAccountType,
        StagingEntryProcessingMode::{Confirmation, Transaction},
    };

    use super::*;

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
        ProfileLanePlan::build(rows(rules))
    }

    fn lane_of<'plan>(plan: &'plan ProfileLanePlan, key: &LaneKey) -> &'plan Lane {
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

        let only_lane = &plan.lanes()[0];
        assert_eq!(plan.lane_for("A", Transaction), Some(only_lane));
        assert_eq!(plan.lane_for("B", Confirmation), Some(only_lane));
        assert_eq!(plan.lane_for("A", Confirmation), None);
        assert_eq!(plan.lane_for("B", Transaction), None);
        assert_eq!(plan.lane_for("Z", Transaction), None);
    }

    #[test]
    fn lanes_are_ordered_by_smallest_key_whatever_the_row_order() {
        let rules: &[(&str, &str, &[&str])] = &[
            ("r3", "M", &["N"]),
            ("r1", "C", &["D"]),
            ("r2", "A", &["B"]),
            ("r4", "C", &["Z"]),
        ];
        let forward = ProfileLanePlan::build(rows(rules));
        let mut reversed_rows = rows(rules);
        reversed_rows.reverse();
        let reversed = ProfileLanePlan::build(reversed_rows);

        assert_eq!(forward, reversed);
        assert_eq!(lane_of(&forward, &txn("A")), &forward.lanes()[0]);
        assert_eq!(lane_of(&forward, &txn("C")), &forward.lanes()[1]);
        assert_eq!(lane_of(&forward, &txn("M")), &forward.lanes()[2]);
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
        let plan = ProfileLanePlan::build([]);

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
