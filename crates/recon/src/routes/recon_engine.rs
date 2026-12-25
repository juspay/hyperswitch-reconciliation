use actix_web::{web, HttpRequest, Responder};
use utoipa::OpenApi;

use api_models::{
    lane_processor::{ProcessorStatusRequest, ProcessorStatusResponse},
    recon_engine::{
        ReconLaneKeyResponse, ReconLaneResponse, ReconProcessorStatusRequest, ReconTriggerResponse,
    },
};
use common_enums::ReconProcessorStatus;

use crate::{
    core,
    services::{api, auth::AdminApiAuth},
};

use super::AppState;

/// OpenAPI documentation for recon engine endpoints
#[derive(OpenApi)]
#[openapi(
    paths(process_staging_entry, process_duplicate_staging_entry, get_processor_status, set_processor_status),
    components(
        schemas(
            ReconTriggerResponse,
            ProcessorStatusResponse<ReconProcessorStatus, ReconLaneResponse>,
            ReconLaneResponse,
            ReconLaneKeyResponse,
            ProcessorStatusRequest<ReconProcessorStatus>
        )
    ),
    tags(
        (name = "Recon Engine", description = "Reconciliation engine processing endpoints"),
    ),
)]
pub struct ReconEngineApi;

#[utoipa::path(
    post,
    path = "/recon_engine/{id}/process",
    tag = "Recon Engine",
    params(
        ("id" = String, Path, description = "Staging entry ID to process")
    ),
    responses(
        (status = 200, description = "Staging entry processed successfully", body = ReconTriggerResponse),
        (status = 401, description = "Unauthorized - Invalid or missing admin API key"),
        (status = 404, description = "Staging entry not found"),
        (status = 500, description = "Internal server error"),
    ),
    security(("ApiKey" = []))
)]
pub async fn process_staging_entry(
    state: web::Data<AppState>,
    path: web::Path<String>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(AdminApiAuth, &http_req, state, |state, _auth| async move {
        Box::pin(core::recon_engine::process_staging_entry(
            state,
            path.into_inner(),
        ))
        .await
    })
    .await
}

#[utoipa::path(
    post,
    path = "/recon_engine/{id}/process_duplicate",
    tag = "Recon Engine",
    params(
        ("id" = String, Path, description = "Staging entry ID to force process (bypass duplicate checks)")
    ),
    responses(
        (status = 200, description = "Staging entry force processed successfully", body = ReconTriggerResponse),
        (status = 401, description = "Unauthorized - Invalid or missing admin API key"),
        (status = 404, description = "Staging entry not found"),
        (status = 500, description = "Internal server error"),
    ),
    security(("ApiKey" = []))
)]
pub async fn process_duplicate_staging_entry(
    state: web::Data<AppState>,
    path: web::Path<String>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(AdminApiAuth, &http_req, state, |state, _auth| async move {
        Box::pin(core::recon_engine::process_duplicate_staging_entry(
            state,
            path.into_inner(),
        ))
        .await
    })
    .await
}

#[utoipa::path(
    get,
    path = "/recon_engine/processor/status",
    tag = "Recon Engine",
    responses(
        (status = 200, description = "Current processor status and lane processing settings", body = ProcessorStatusResponse<ReconProcessorStatus, ReconLaneResponse>),
        (status = 500, description = "Internal server error"),
    ),
    security(("ApiKey" = [])),
)]
pub async fn get_processor_status(
    state: web::Data<AppState>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(AdminApiAuth, &http_req, state, |state, _auth| async move {
        core::recon_engine::get_processor_status(&state).await
    })
    .await
}

#[utoipa::path(
    post,
    path = "/recon_engine/processor/status",
    tag = "Recon Engine",
    request_body = ProcessorStatusRequest<ReconProcessorStatus>,
    responses(
        (status = 200, description = "Processor status and lane processing settings updated"),
        (status = 400, description = "Invalid status, processing mode or lane limit"),
        (status = 500, description = "Internal server error"),
    ),
    security(("ApiKey" = [])),
)]
pub async fn set_processor_status(
    state: web::Data<AppState>,
    req: web::Json<ReconProcessorStatusRequest>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(AdminApiAuth, &http_req, state, |state, _auth| async move {
        core::recon_engine::set_processor_status(state, req.into_inner()).await
    })
    .await
}
