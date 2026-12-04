use std::collections::{BTreeSet, HashMap};

pub type FlowPath = Vec<String>;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct FlowPathDiff {
    pub extended: Vec<(String, FlowPath)>,
    pub inserted: Vec<FlowPath>,
    pub unmatched: Vec<String>,
}

pub fn list_complete_paths(
    anchor_transaction_id: &str,
    successors: &HashMap<String, BTreeSet<String>>,
) -> Vec<FlowPath> {
    let mut complete_paths = Vec::new();
    let mut open_paths = vec![vec![anchor_transaction_id.to_owned()]];

    while let Some(path) = open_paths.pop() {
        let next_transaction_ids: Vec<&String> = path
            .last()
            .and_then(|transaction_id| successors.get(transaction_id))
            .into_iter()
            .flatten()
            .filter(|transaction_id| !path.contains(transaction_id))
            .collect();

        if next_transaction_ids.is_empty() {
            complete_paths.push(path);
            continue;
        }

        for transaction_id in next_transaction_ids {
            let mut next_path = path.clone();
            next_path.push(transaction_id.clone());
            open_paths.push(next_path);
        }
    }

    complete_paths.sort();
    complete_paths
}

pub fn diff_flow_paths(
    stored_paths: Vec<(String, FlowPath)>,
    desired_paths: Vec<FlowPath>,
) -> FlowPathDiff {
    let mut remaining_paths = desired_paths;
    remaining_paths.sort();

    let mut unkept_paths = Vec::new();
    for (transaction_flow_id, stored_path) in stored_paths {
        match remaining_paths.iter().position(|path| *path == stored_path) {
            Some(position) => {
                remaining_paths.remove(position);
            }
            None => unkept_paths.push((transaction_flow_id, stored_path)),
        }
    }

    let mut diff = FlowPathDiff::default();
    for (transaction_flow_id, stored_path) in unkept_paths {
        match remaining_paths
            .iter()
            .position(|path| path.len() > stored_path.len() && path.starts_with(&stored_path))
        {
            Some(position) => diff
                .extended
                .push((transaction_flow_id, remaining_paths.remove(position))),
            None => diff.unmatched.push(transaction_flow_id),
        }
    }

    diff.inserted = remaining_paths;
    diff
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(transaction_ids: &[&str]) -> FlowPath {
        transaction_ids
            .iter()
            .map(|transaction_id| (*transaction_id).to_owned())
            .collect()
    }

    fn successors(edges: &[(&str, &str)]) -> HashMap<String, BTreeSet<String>> {
        let mut successors: HashMap<String, BTreeSet<String>> = HashMap::new();
        for (upstream_transaction_id, downstream_transaction_id) in edges {
            successors
                .entry((*upstream_transaction_id).to_owned())
                .or_default()
                .insert((*downstream_transaction_id).to_owned());
        }
        successors
    }

    fn stored(transaction_flow_id: &str, transaction_ids: &[&str]) -> (String, FlowPath) {
        (transaction_flow_id.to_owned(), path(transaction_ids))
    }

    #[test]
    fn lists_a_chain_as_one_path() {
        let successors = successors(&[("p1", "s1"), ("s1", "b1")]);

        assert_eq!(
            list_complete_paths("p1", &successors),
            vec![path(&["p1", "s1", "b1"])]
        );
    }

    #[test]
    fn lists_one_path_per_branch_of_a_split_that_rejoins() {
        let successors = successors(&[("p5", "s4"), ("p5", "s3"), ("s3", "b3"), ("s4", "b3")]);

        assert_eq!(
            list_complete_paths("p5", &successors),
            vec![path(&["p5", "s3", "b3"]), path(&["p5", "s4", "b3"])]
        );
    }

    #[test]
    fn lists_an_anchor_without_successors_as_a_path_of_its_own() {
        assert_eq!(
            list_complete_paths("p1", &HashMap::new()),
            vec![path(&["p1"])]
        );
    }

    #[test]
    fn ends_a_path_where_every_successor_is_already_on_it() {
        let successors = successors(&[("p1", "s1"), ("s1", "p1"), ("s1", "b1"), ("b1", "s1")]);

        assert_eq!(
            list_complete_paths("p1", &successors),
            vec![path(&["p1", "s1", "b1"])]
        );
    }

    #[test]
    fn sorts_paths_by_their_transaction_ids() {
        let successors = successors(&[("p1", "c1"), ("p1", "a1"), ("a1", "z1"), ("p1", "b1")]);

        assert_eq!(
            list_complete_paths("p1", &successors),
            vec![
                path(&["p1", "a1", "z1"]),
                path(&["p1", "b1"]),
                path(&["p1", "c1"]),
            ]
        );
    }

    #[test]
    fn keeps_stored_paths_that_are_still_complete() {
        let diff = diff_flow_paths(
            vec![stored("flow_1", &["p1", "s1"])],
            vec![path(&["p1", "s1"])],
        );

        assert_eq!(diff, FlowPathDiff::default());
    }

    #[test]
    fn inserts_every_path_when_nothing_is_stored() {
        let diff = diff_flow_paths(Vec::new(), vec![path(&["p1", "s2"]), path(&["p1", "s1"])]);

        assert_eq!(
            diff,
            FlowPathDiff {
                inserted: vec![path(&["p1", "s1"]), path(&["p1", "s2"])],
                ..FlowPathDiff::default()
            }
        );
    }

    #[test]
    fn extends_a_stored_prefix_to_the_first_path_it_starts_and_inserts_the_rest() {
        let diff = diff_flow_paths(
            vec![stored("flow_1", &["p1", "s1"])],
            vec![path(&["p1", "s1", "b2"]), path(&["p1", "s1", "b1"])],
        );

        assert_eq!(
            diff,
            FlowPathDiff {
                extended: vec![stored("flow_1", &["p1", "s1", "b1"])],
                inserted: vec![path(&["p1", "s1", "b2"])],
                unmatched: Vec::new(),
            }
        );
    }

    #[test]
    fn keeps_extends_and_inserts_together() {
        let diff = diff_flow_paths(
            vec![
                stored("flow_1", &["p1", "s1", "b1"]),
                stored("flow_2", &["p1", "s2"]),
            ],
            vec![
                path(&["p1", "s3"]),
                path(&["p1", "s2", "b2"]),
                path(&["p1", "s1", "b1"]),
            ],
        );

        assert_eq!(
            diff,
            FlowPathDiff {
                extended: vec![stored("flow_2", &["p1", "s2", "b2"])],
                inserted: vec![path(&["p1", "s3"])],
                unmatched: Vec::new(),
            }
        );
    }

    #[test]
    fn reports_stored_paths_that_match_nothing() {
        let diff = diff_flow_paths(
            vec![stored("flow_1", &["p1", "s1"])],
            vec![path(&["p1", "s10"])],
        );

        assert_eq!(
            diff,
            FlowPathDiff {
                extended: Vec::new(),
                inserted: vec![path(&["p1", "s10"])],
                unmatched: vec!["flow_1".to_owned()],
            }
        );
    }
}
