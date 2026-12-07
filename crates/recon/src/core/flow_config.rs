use api_models::flow_config::{
    FlowConfigCreateRequest, FlowConfigUpdateRequest, GetFlowConfigResponse,
};
use common_types::flow::{FlowConfigData, FlowConfigDataV1, ListFlowConfigsFilters};
use common_utils::auth::AuthContext;
use diesel_models::flow_config::{FlowConfigNew, FlowConfigUpdate};
use error_stack::ResultExt;
use storage_impl::flow_config::{FlowConfigReadInterface, FlowConfigWriteInterface};

use crate::{
    errors::{
        conversions::StorageErrorExt,
        flow_config::{FlowConfigError, FlowConfigResponse},
    },
    types::ApplicationResponse,
    utils::flow_config::{FlowConfigExt, FlowConfigValidator},
    AppState,
};

pub async fn get_flow_config_by_id(
    state: &AppState,
    flow_config_id: &str,
    auth_context: AuthContext,
) -> FlowConfigResponse<GetFlowConfigResponse> {
    let config = state
        .store
        .find_flow_config_by_profile_id_and_flow_config_id(&auth_context.profile_id, flow_config_id)
        .await
        .to_not_found_response(|| FlowConfigError::FlowConfigNotFound {
            flow_config_id: flow_config_id.to_owned(),
        })?;

    Ok(ApplicationResponse::json(config.to_api_response()))
}

pub async fn list_flow_configs_by_profile_id(
    state: &AppState,
    profile_id: &str,
    filters: ListFlowConfigsFilters,
) -> FlowConfigResponse<Vec<GetFlowConfigResponse>> {
    let configs = state
        .store
        .list_flow_configs_by_profile_id(profile_id, filters)
        .await
        .change_context(FlowConfigError::InternalServerError)?;

    Ok(ApplicationResponse::json(
        configs
            .into_iter()
            .map(|config| config.to_api_response())
            .collect(),
    ))
}

pub async fn create_flow_config(
    state: &AppState,
    request: FlowConfigCreateRequest,
    auth_context: AuthContext,
) -> FlowConfigResponse<GetFlowConfigResponse> {
    request
        .validate_with_db(state, &auth_context.profile_id)
        .await?;

    let new_config = FlowConfigNew::new(
        request.name,
        request.description,
        auth_context.profile_id,
        request.anchor_rule_id,
        FlowConfigData::V1(FlowConfigDataV1 {
            adjacency: request.adjacency,
        }),
    );
    let config = state
        .store
        .insert_flow_config(new_config)
        .await
        .change_context(FlowConfigError::InternalServerError)?;

    Ok(ApplicationResponse::json_created(config.to_api_response()))
}

pub async fn update_flow_config(
    state: &AppState,
    flow_config_id: &str,
    request: FlowConfigUpdateRequest,
    auth_context: AuthContext,
) -> FlowConfigResponse<GetFlowConfigResponse> {
    let config = state
        .store
        .find_flow_config_by_profile_id_and_flow_config_id(&auth_context.profile_id, flow_config_id)
        .await
        .to_not_found_response(|| FlowConfigError::FlowConfigNotFound {
            flow_config_id: flow_config_id.to_owned(),
        })?;

    let config = if request.name.is_some() || request.description.is_some() {
        let update = FlowConfigUpdate::DetailsUpdate {
            name: request.name,
            description: request.description,
        };
        state
            .store
            .update_flow_config_by_profile_id_and_flow_config_id(
                &auth_context.profile_id,
                flow_config_id,
                update,
            )
            .await
            .to_not_found_response(|| FlowConfigError::FlowConfigNotFound {
                flow_config_id: flow_config_id.to_owned(),
            })?
    } else {
        config
    };

    let config = if let Some(is_active) = request.is_active {
        let update = FlowConfigUpdate::ActiveUpdate { is_active };
        state
            .store
            .update_flow_config_by_profile_id_and_flow_config_id(
                &auth_context.profile_id,
                flow_config_id,
                update,
            )
            .await
            .to_not_found_response(|| FlowConfigError::FlowConfigNotFound {
                flow_config_id: flow_config_id.to_owned(),
            })?
    } else {
        config
    };

    Ok(ApplicationResponse::json(config.to_api_response()))
}
