use actix_web::{web, HttpRequest, Responder};
use api_models::flow_processor::{
    FlowProcessorStatusRequest, FlowProcessorStatusResponse, FlowTriggerResponse,
};
use common_types::permissions::Permission;
use utoipa::OpenApi;

use crate::{
    core,
    services::{
        api,
        auth::{AdminApiAuth, Auth, AuthType},
    },
};

use super::AppState;

#[derive(OpenApi)]
#[openapi(
    paths(get_processor_status, set_processor_status, enqueue_entry_link, process_entry_link),
    components(schemas(FlowProcessorStatusResponse, FlowProcessorStatusRequest, FlowTriggerResponse)),
    tags(
        (name = "Flow Processor", description = "Transaction flow processor controls and enqueue endpoints"),
    ),
)]
pub struct FlowProcessorApi;

#[utoipa::path(
    get,
    path = "/flow_processor/status",
    tag = "Flow Processor",
    responses(
        (status = 200, description = "Current processor status", body = FlowProcessorStatusResponse),
        (status = 401, description = "Unauthorized - Invalid or missing admin API key"),
        (status = 500, description = "Internal server error"),
    ),
    security(("ApiKey" = [])),
)]
pub async fn get_processor_status(
    state: web::Data<AppState>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(AdminApiAuth, &http_req, state, |state, _auth| async move {
        core::flow_processor::get_processor_status(&state).await
    })
    .await
}

#[utoipa::path(
    post,
    path = "/flow_processor/status",
    tag = "Flow Processor",
    request_body = FlowProcessorStatusRequest,
    responses(
        (status = 200, description = "Processor status updated"),
        (status = 400, description = "Invalid status value"),
        (status = 401, description = "Unauthorized - Invalid or missing admin API key"),
        (status = 500, description = "Internal server error"),
    ),
    security(("ApiKey" = [])),
)]
pub async fn set_processor_status(
    state: web::Data<AppState>,
    req: web::Json<FlowProcessorStatusRequest>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(AdminApiAuth, &http_req, state, |state, _auth| async move {
        core::flow_processor::set_processor_status(state, req.status).await
    })
    .await
}

#[utoipa::path(
    post,
    path = "/flow_processor/{entry_link_id}/enqueue",
    tag = "Flow Processor",
    params(
        ("entry_link_id" = String, Path, description = "Entry link ID to enqueue for flow processing")
    ),
    responses(
        (status = 200, description = "Entry link flow status and data reset to pending for processing"),
        (status = 400, description = "Invalid entry link flow status - only failed entry links can be enqueued"),
        (status = 401, description = "Unauthorized - Invalid or missing JWT token"),
        (status = 403, description = "Forbidden - Missing transaction write permission"),
        (status = 404, description = "Entry link not found or does not belong to authenticated user's profile"),
        (status = 500, description = "Internal server error"),
    ),
    security(("Bearer" = [])),
)]
pub async fn enqueue_entry_link(
    state: web::Data<AppState>,
    path: web::Path<String>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(
        Auth::new([AuthType::Dashboard]).check(Permission::ProfileReconTransactionWrite),
        &http_req,
        state,
        |state, auth| async move {
            core::flow_processor::enqueue_entry_link(state, path.into_inner(), auth).await
        },
    )
    .await
}

#[utoipa::path(
    post,
    path = "/flow_processor/{entry_link_id}/process",
    tag = "Flow Processor",
    params(
        ("entry_link_id" = String, Path, description = "Entry link ID to process inline")
    ),
    responses(
        (status = 200, description = "Flow processing completed or a processing failure was recorded", body = FlowTriggerResponse),
        (status = 400, description = "Only entry links pending flow processing can be processed"),
        (status = 401, description = "Unauthorized - Invalid or missing admin API key"),
        (status = 404, description = "Entry link not found"),
        (status = 500, description = "Internal server error"),
    ),
    security(("ApiKey" = [])),
)]
pub async fn process_entry_link(
    state: web::Data<AppState>,
    path: web::Path<String>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(AdminApiAuth, &http_req, state, |state, _auth| async move {
        Box::pin(core::flow_processor::process_entry_link(
            state,
            path.into_inner(),
        ))
        .await
    })
    .await
}
