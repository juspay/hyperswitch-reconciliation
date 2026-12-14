use common_types::flow::ListFlowConfigsFilters;
use diesel_models::flow_config::FlowConfig;
use error_stack::{Report, ResultExt};
use recon_domain_models::entry_link::DomainEntryLink;

use storage_impl::flow_config::FlowConfigReadInterface;

use crate::{
    domain::flow_processor::{FlowProcessingError, FlowProcessingResult},
    routes::AppState,
};

pub async fn flow_orchestration(
    state: &AppState,
    entry_link: &DomainEntryLink,
) -> FlowProcessingResult<Vec<FlowConfig>> {
    let active_flow_configs = state
        .store
        .list_flow_configs_by_profile_id(
            &entry_link.profile_id,
            ListFlowConfigsFilters {
                is_active: Some(true),
                rule_id: None,
            },
        )
        .await
        .change_context(FlowProcessingError::DatabaseError)?;

    let eligible_flow_configs: Vec<FlowConfig> = active_flow_configs
        .into_iter()
        .filter(|flow_config| {
            flow_config
                .config_data
                .contains_link_config(&entry_link.link_config_id)
        })
        .collect();

    if eligible_flow_configs.is_empty() {
        return Err(Report::new(FlowProcessingError::NoFlowConfigFound));
    }

    Ok(eligible_flow_configs)
}
