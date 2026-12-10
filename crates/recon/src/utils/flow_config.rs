use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use api_models::flow_config::{
    FlowConfigCreateRequest, GetFlowConfigResponse, GetTransactionFlowResponse,
    RuleAdjacency as ApiRuleAdjacency,
};
use common_types::flow::{FlowConfigData, FlowConfigDataV1, FlowPayload, RuleAdjacency};
use diesel_models::{
    flow_config::FlowConfig,
    link_config::{LinkConfig, LinkConfigListFilter},
    transaction_flow::TransactionFlow,
};
use error_stack::{Report, ResultExt};
use storage_impl::link_config::LinkConfigReadInterface;

use crate::{
    domain::flow_processor::MAX_FLOW_DEPTH,
    errors::flow_config::{FlowConfigError, FlowConfigResult},
    AppState,
};

pub trait FlowConfigAdjacencyApiExt {
    fn to_diesel_model(self) -> FlowConfigData;
}

impl FlowConfigAdjacencyApiExt for Vec<ApiRuleAdjacency> {
    fn to_diesel_model(self) -> FlowConfigData {
        FlowConfigData::V1(FlowConfigDataV1 {
            adjacency: self
                .into_iter()
                .map(|rule_adjacency| RuleAdjacency {
                    rule_id: rule_adjacency.rule_id,
                    link_config_ids: rule_adjacency.link_config_ids,
                })
                .collect(),
        })
    }
}

pub trait FlowConfigExt {
    fn to_api_response(self) -> GetFlowConfigResponse;
}

impl FlowConfigExt for FlowConfig {
    fn to_api_response(self) -> GetFlowConfigResponse {
        let adjacency = match self.config_data {
            FlowConfigData::V1(config_data) => config_data
                .adjacency
                .into_iter()
                .map(|rule_adjacency| ApiRuleAdjacency {
                    rule_id: rule_adjacency.rule_id,
                    link_config_ids: rule_adjacency.link_config_ids,
                })
                .collect(),
        };

        GetFlowConfigResponse {
            name: self.name,
            description: self.description,
            flow_config_id: self.id,
            profile_id: self.profile_id,
            anchor_rule_id: self.anchor_rule_id,
            adjacency,
            is_active: self.is_active,
            created_at: self.created_at,
            last_modified_at: self.last_modified_at,
        }
    }
}

pub trait TransactionFlowExt {
    fn to_api_response(self) -> GetTransactionFlowResponse;
}

impl TransactionFlowExt for TransactionFlow {
    fn to_api_response(self) -> GetTransactionFlowResponse {
        let FlowPayload::V1(payload) = self.payload;

        GetTransactionFlowResponse {
            transaction_flow_id: self.id,
            profile_id: self.profile_id,
            flow_config_id: self.flow_config_id,
            anchor_transaction_id: self.anchor_transaction_id,
            transaction_ids: payload
                .nodes
                .into_iter()
                .map(|node| node.logical_transaction_id)
                .collect(),
            created_at: self.created_at,
            last_modified_at: self.last_modified_at,
        }
    }
}

#[async_trait::async_trait]
pub trait FlowConfigValidator {
    async fn validate_with_db(&self, state: &AppState, profile_id: &str) -> FlowConfigResult<()>;
}

#[async_trait::async_trait]
impl FlowConfigValidator for FlowConfigCreateRequest {
    async fn validate_with_db(&self, state: &AppState, profile_id: &str) -> FlowConfigResult<()> {
        if !self
            .adjacency
            .iter()
            .any(|rule_adjacency| rule_adjacency.rule_id == self.anchor_rule_id)
        {
            return Err(invalid_flow_config(format!(
                "Anchor rule {} must list at least one link config",
                self.anchor_rule_id
            )));
        }

        let link_configs = state
            .store
            .list_link_configs_by_profile_id(profile_id, LinkConfigListFilter::default())
            .await
            .change_context(FlowConfigError::InternalServerError)?;
        let link_configs: HashMap<&str, &LinkConfig> = link_configs
            .iter()
            .map(|link_config| (link_config.id.as_str(), link_config))
            .collect();

        let mut listed_rule_ids = HashSet::new();
        let mut listed_link_config_ids = HashSet::new();
        let mut next_rule_ids: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for ApiRuleAdjacency {
            rule_id,
            link_config_ids,
        } in &self.adjacency
        {
            if !listed_rule_ids.insert(rule_id) {
                return Err(invalid_flow_config(format!(
                    "Rule {rule_id} is listed more than once"
                )));
            }

            if link_config_ids.is_empty() {
                return Err(invalid_flow_config(format!(
                    "Rule {rule_id} must list at least one link config"
                )));
            }

            for link_config_id in link_config_ids {
                if !listed_link_config_ids.insert(link_config_id) {
                    return Err(invalid_flow_config(format!(
                        "Link config {link_config_id} is listed more than once"
                    )));
                }

                let link_config = link_configs.get(link_config_id.as_str()).ok_or_else(|| {
                    FlowConfigError::LinkConfigNotFound {
                        link_config_id: link_config_id.clone(),
                    }
                })?;

                if link_config.confirmation_rule_id != *rule_id {
                    return Err(invalid_flow_config(format!(
                        "Link config {link_config_id} must be listed under its confirmation rule {}",
                        link_config.confirmation_rule_id
                    )));
                }

                next_rule_ids
                    .entry(rule_id.as_str())
                    .or_default()
                    .insert(link_config.transaction_rule_id.as_str());
            }
        }

        validate_rule_chains(&self.anchor_rule_id, &next_rule_ids)
    }
}

fn validate_rule_chains(
    anchor_rule_id: &str,
    next_rule_ids: &BTreeMap<&str, BTreeSet<&str>>,
) -> FlowConfigResult<()> {
    let mut chain_lengths = HashMap::new();
    let longest_chain = chain_length(
        anchor_rule_id,
        next_rule_ids,
        &mut Vec::new(),
        &mut chain_lengths,
    )?;

    if longest_chain > MAX_FLOW_DEPTH {
        return Err(rule_chain_too_long());
    }

    if let Some(rule_id) = next_rule_ids
        .keys()
        .find(|rule_id| !chain_lengths.contains_key(**rule_id))
    {
        return Err(invalid_flow_config(format!(
            "Rule {rule_id} can't be reached from the anchor rule {anchor_rule_id}"
        )));
    }

    Ok(())
}

pub fn longest_rule_chain(
    anchor_rule_id: &str,
    config_data: &FlowConfigData,
    transaction_rule_ids: &HashMap<&str, &str>,
) -> FlowConfigResult<usize> {
    let FlowConfigData::V1(config_data) = config_data;

    let mut next_rule_ids: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for RuleAdjacency {
        rule_id,
        link_config_ids,
    } in &config_data.adjacency
    {
        for link_config_id in link_config_ids {
            if let Some(&next_rule_id) = transaction_rule_ids.get(link_config_id.as_str()) {
                next_rule_ids
                    .entry(rule_id.as_str())
                    .or_default()
                    .insert(next_rule_id);
            }
        }
    }

    chain_length(
        anchor_rule_id,
        &next_rule_ids,
        &mut Vec::new(),
        &mut HashMap::new(),
    )
}

fn chain_length<'a>(
    rule_id: &'a str,
    next_rule_ids: &BTreeMap<&'a str, BTreeSet<&'a str>>,
    path: &mut Vec<&'a str>,
    chain_lengths: &mut HashMap<&'a str, usize>,
) -> FlowConfigResult<usize> {
    if path.contains(&rule_id) {
        return Err(invalid_flow_config(format!(
            "Link configs form a loop through rule {rule_id}"
        )));
    }

    if let Some(&length) = chain_lengths.get(rule_id) {
        return Ok(length);
    }

    if path.len() >= MAX_FLOW_DEPTH {
        return Err(rule_chain_too_long());
    }

    path.push(rule_id);
    let mut length = 1;
    for &next_rule_id in next_rule_ids.get(rule_id).into_iter().flatten() {
        length = length.max(chain_length(next_rule_id, next_rule_ids, path, chain_lengths)? + 1);
    }
    path.pop();

    chain_lengths.insert(rule_id, length);
    Ok(length)
}

fn rule_chain_too_long() -> Report<FlowConfigError> {
    invalid_flow_config(format!(
        "Rule chains can't be longer than {MAX_FLOW_DEPTH} rules"
    ))
}

fn invalid_flow_config(message: String) -> Report<FlowConfigError> {
    Report::new(FlowConfigError::InvalidFlowConfig { message })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph<'a>(edges: &[(&'a str, &'a str)]) -> BTreeMap<&'a str, BTreeSet<&'a str>> {
        let mut next_rule_ids: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for &(rule_id, next_rule_id) in edges {
            next_rule_ids
                .entry(rule_id)
                .or_default()
                .insert(next_rule_id);
        }
        next_rule_ids
    }

    fn chain_rule_ids(prefix: &str, length: usize) -> Vec<String> {
        (0..length)
            .map(|index| format!("{prefix}{index:02}"))
            .collect()
    }

    fn chain_edges(rule_ids: &[String]) -> Vec<(&str, &str)> {
        rule_ids
            .iter()
            .zip(rule_ids.iter().skip(1))
            .map(|(rule_id, next_rule_id)| (rule_id.as_str(), next_rule_id.as_str()))
            .collect()
    }

    fn error_message(result: FlowConfigResult<()>) -> Option<String> {
        result
            .err()
            .map(|error| error.current_context().to_string())
    }

    #[test]
    fn accepts_a_chain() {
        let next_rule_ids = graph(&[("a", "b"), ("b", "c")]);

        assert_eq!(
            error_message(validate_rule_chains("a", &next_rule_ids)),
            None
        );
    }

    #[test]
    fn accepts_a_split_that_rejoins() {
        let next_rule_ids = graph(&[("a", "b"), ("a", "c"), ("b", "d"), ("c", "d")]);

        assert_eq!(
            error_message(validate_rule_chains("a", &next_rule_ids)),
            None
        );
    }

    #[test]
    fn accepts_a_chain_of_the_maximum_length() {
        let rule_ids = chain_rule_ids("r", MAX_FLOW_DEPTH);
        let next_rule_ids = graph(&chain_edges(&rule_ids));

        assert_eq!(
            error_message(validate_rule_chains("r00", &next_rule_ids)),
            None
        );
    }

    #[test]
    fn rejects_a_chain_longer_than_the_maximum() {
        let rule_ids = chain_rule_ids("r", MAX_FLOW_DEPTH + 1);
        let next_rule_ids = graph(&chain_edges(&rule_ids));

        assert_eq!(
            error_message(validate_rule_chains("r00", &next_rule_ids)),
            Some(format!(
                "Invalid flow config: Rule chains can't be longer than {MAX_FLOW_DEPTH} rules"
            ))
        );
    }

    #[test]
    fn rejects_a_chain_made_too_long_by_a_second_route_into_a_shared_rule() {
        // The shared chain is checked first through the direct route, which is
        // within the limit; the longer route through "x" then reuses its length.
        let shared_rule_ids = chain_rule_ids("m", MAX_FLOW_DEPTH - 1);
        let mut edges = chain_edges(&shared_rule_ids);
        edges.extend([("a", "m00"), ("a", "x"), ("x", "m00")]);
        let next_rule_ids = graph(&edges);

        assert_eq!(
            error_message(validate_rule_chains("a", &next_rule_ids)),
            Some(format!(
                "Invalid flow config: Rule chains can't be longer than {MAX_FLOW_DEPTH} rules"
            ))
        );
    }

    #[test]
    fn rejects_a_loop() {
        let next_rule_ids = graph(&[("a", "b"), ("b", "c"), ("c", "b")]);

        assert_eq!(
            error_message(validate_rule_chains("a", &next_rule_ids)),
            Some("Invalid flow config: Link configs form a loop through rule b".to_owned())
        );
    }

    #[test]
    fn rejects_a_link_config_that_leads_back_to_its_own_rule() {
        let next_rule_ids = graph(&[("a", "a")]);

        assert_eq!(
            error_message(validate_rule_chains("a", &next_rule_ids)),
            Some("Invalid flow config: Link configs form a loop through rule a".to_owned())
        );
    }

    #[test]
    fn rejects_a_rule_the_anchor_cannot_reach() {
        let next_rule_ids = graph(&[("a", "b"), ("x", "y")]);

        assert_eq!(
            error_message(validate_rule_chains("a", &next_rule_ids)),
            Some("Invalid flow config: Rule x can't be reached from the anchor rule a".to_owned())
        );
    }

    fn config_data(adjacency: Vec<(&str, Vec<&str>)>) -> FlowConfigData {
        FlowConfigData::V1(FlowConfigDataV1 {
            adjacency: adjacency
                .into_iter()
                .map(|(rule_id, link_config_ids)| RuleAdjacency {
                    rule_id: rule_id.to_owned(),
                    link_config_ids: link_config_ids.into_iter().map(str::to_owned).collect(),
                })
                .collect(),
        })
    }

    #[rstest::rstest]
    #[case::anchor_only(vec![], vec![], 1)]
    #[case::chain(
        vec![("a", vec!["ab"]), ("b", vec!["bc"])],
        vec![("ab", "b"), ("bc", "c")],
        3
    )]
    #[case::longer_branch_wins(
        vec![("a", vec!["ab", "ac"]), ("b", vec!["bd"]), ("d", vec!["de"])],
        vec![("ab", "b"), ("ac", "c"), ("bd", "d"), ("de", "e")],
        4
    )]
    #[case::unknown_link_config_adds_no_leg(
        vec![("a", vec!["ab", "gone"])],
        vec![("ab", "b")],
        2
    )]
    fn longest_rule_chain_counts_rules(
        #[case] adjacency: Vec<(&str, Vec<&str>)>,
        #[case] transaction_rule_ids: Vec<(&str, &str)>,
        #[case] expected: usize,
    ) {
        let transaction_rule_ids = transaction_rule_ids.into_iter().collect();

        assert_eq!(
            longest_rule_chain("a", &config_data(adjacency), &transaction_rule_ids).ok(),
            Some(expected)
        );
    }
}
