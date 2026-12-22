use actix_web::{web, HttpRequest, Responder};
use api_models::flow_config::{
    FlowConfigCreateRequest, FlowConfigUpdateRequest, GetFlowConfigResponse,
    GetTransactionFlowResponse, RuleAdjacency,
};
use common_types::{flow::ListFlowConfigsFilters, permissions::Permission};
use utoipa::OpenApi;

use super::AppState;
use crate::{
    core,
    services::{
        api,
        auth::{AdminApiAuth, Auth, AuthType},
    },
};

#[derive(OpenApi)]
#[openapi(
    paths(
        create_flow_config,
        update_flow_config,
        get_flow_config_by_id,
        list_flow_configs_by_profile_id,
        list_transaction_flows_by_flow_config_id
    ),
    components(schemas(
        FlowConfigCreateRequest,
        FlowConfigUpdateRequest,
        GetFlowConfigResponse,
        RuleAdjacency,
        GetTransactionFlowResponse
    )),
    tags((name = "Flow Configs", description = "Transaction flow configuration management endpoints")),
)]
pub struct FlowConfigApi;

#[utoipa::path(
    get,
    path = "/flow_configs/{flow_config_id}",
    tag = "Flow Configs",
    params(("flow_config_id" = String, Path, description = "Flow config ID")),
    responses(
        (status = 200, description = "Flow config retrieved successfully", body = GetFlowConfigResponse),
        (status = 401, description = "Unauthorized - invalid or missing JWT token"),
        (status = 403, description = "Insufficient permissions"),
        (status = 404, description = "Flow config not found"),
        (status = 500, description = "Internal server error"),
    ),
    security(("Bearer" = [])),
)]
pub async fn get_flow_config_by_id(
    state: web::Data<AppState>,
    path: web::Path<String>,
    http_req: HttpRequest,
) -> impl Responder {
    let flow_config_id = path.into_inner();
    api::server_wrap(
        Auth::new([AuthType::Dashboard]).check(Permission::ProfileReconRuleRead),
        &http_req,
        state,
        |state, auth| async move {
            core::flow_config::get_flow_config_by_id(&state, &flow_config_id, auth).await
        },
    )
    .await
}

#[utoipa::path(
    get,
    path = "/flow_configs",
    tag = "Flow Configs",
    params(ListFlowConfigsFilters),
    responses(
        (status = 200, description = "Flow configs retrieved successfully", body = Vec<GetFlowConfigResponse>),
        (status = 401, description = "Unauthorized - invalid or missing JWT token"),
        (status = 403, description = "Insufficient permissions"),
        (status = 500, description = "Internal server error"),
    ),
    security(("Bearer" = [])),
)]
pub async fn list_flow_configs_by_profile_id(
    state: web::Data<AppState>,
    query: web::Query<ListFlowConfigsFilters>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(
        Auth::new([AuthType::Dashboard]).check(Permission::ProfileReconRuleRead),
        &http_req,
        state,
        |state, auth| async move {
            core::flow_config::list_flow_configs_by_profile_id(
                &state,
                &auth.profile_id,
                query.into_inner(),
            )
            .await
        },
    )
    .await
}

#[utoipa::path(
    post,
    path = "/flow_configs",
    tag = "Flow Configs",
    request_body = FlowConfigCreateRequest,
    responses(
        (status = 201, description = "Flow config created successfully", body = GetFlowConfigResponse),
        (status = 400, description = "Bad request - validation failed"),
        (status = 401, description = "Unauthorized - invalid or missing JWT token"),
        (status = 403, description = "Insufficient permissions"),
        (status = 404, description = "Link config not found"),
        (status = 500, description = "Internal server error"),
    ),
    security(("Bearer" = [])),
)]
pub async fn create_flow_config(
    state: web::Data<AppState>,
    req: web::Json<FlowConfigCreateRequest>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(
        Auth::new([AuthType::Dashboard]).check(Permission::ProfileReconRuleWrite),
        &http_req,
        state,
        |state, auth| async move {
            core::flow_config::create_flow_config(&state, req.into_inner(), auth).await
        },
    )
    .await
}

#[utoipa::path(
    put,
    path = "/flow_configs/{flow_config_id}",
    tag = "Flow Configs",
    params(("flow_config_id" = String, Path, description = "Flow config ID")),
    request_body = FlowConfigUpdateRequest,
    responses(
        (status = 200, description = "Flow config updated successfully", body = GetFlowConfigResponse),
        (status = 401, description = "Unauthorized - invalid or missing JWT token"),
        (status = 403, description = "Insufficient permissions"),
        (status = 404, description = "Flow config not found"),
        (status = 500, description = "Internal server error"),
    ),
    security(("Bearer" = [])),
)]
pub async fn update_flow_config(
    state: web::Data<AppState>,
    path: web::Path<String>,
    req: web::Json<FlowConfigUpdateRequest>,
    http_req: HttpRequest,
) -> impl Responder {
    let flow_config_id = path.into_inner();
    api::server_wrap(
        Auth::new([AuthType::Dashboard]).check(Permission::ProfileReconRuleWrite),
        &http_req,
        state,
        |state, auth| async move {
            core::flow_config::update_flow_config(&state, &flow_config_id, req.into_inner(), auth)
                .await
        },
    )
    .await
}

#[utoipa::path(
    get,
    path = "/flow_configs/{flow_config_id}/transaction_flows",
    tag = "Flow Configs",
    params(("flow_config_id" = String, Path, description = "Flow config ID")),
    responses(
        (status = 200, description = "Transaction flows stored for the flow config", body = Vec<GetTransactionFlowResponse>),
        (status = 401, description = "Unauthorized - Invalid or missing admin API key"),
        (status = 500, description = "Internal server error"),
    ),
    security(("ApiKey" = [])),
)]
pub async fn list_transaction_flows_by_flow_config_id(
    state: web::Data<AppState>,
    path: web::Path<String>,
    http_req: HttpRequest,
) -> impl Responder {
    let flow_config_id = path.into_inner();
    api::server_wrap(AdminApiAuth, &http_req, state, |state, _auth| async move {
        core::flow_config::list_transaction_flows_by_flow_config_id(&state, &flow_config_id).await
    })
    .await
}
