use actix_web::{web, HttpRequest, Responder};
use api_models::{
    bulk_operations::{
        BulkOperationResultItem, LinkingBulkAction, LinkingBulkOperationRequest,
        LinkingBulkSelection,
    },
    lane_processor::{ProcessorStatusRequest, ProcessorStatusResponse},
    linking_processor::{
        ApiEntryLinkingStatus, ApiListLinkingEntriesFilters, LinkingLaneResponse,
        LinkingProcessorStatusRequest, LinkingTriggerResponse, VoidLinkingRequest,
    },
};
use common_enums::LinkingProcessorStatus;
use common_types::permissions::Permission;
use utoipa::OpenApi;

use crate::{
    core,
    services::{
        api,
        auth::{AdminApiAuth, JwtAuth},
    },
};

use super::AppState;

#[derive(OpenApi)]
#[openapi(
    paths(get_processor_status, set_processor_status, enqueue_entry, process_entry, void_entry_linking, execute_linking_bulk_operations),
    components(
        schemas(
            ProcessorStatusResponse<LinkingProcessorStatus, LinkingLaneResponse>,
            LinkingLaneResponse,
            ProcessorStatusRequest<LinkingProcessorStatus>,
            LinkingTriggerResponse,
            VoidLinkingRequest,
            LinkingBulkOperationRequest,
            LinkingBulkAction,
            LinkingBulkSelection,
            ApiEntryLinkingStatus,
            ApiListLinkingEntriesFilters,
            BulkOperationResultItem,
        )
    ),
    tags(
        (name = "Linking Processor", description = "Entry linking processor controls and enqueue endpoints"),
    ),
)]
pub struct LinkingProcessorApi;

#[utoipa::path(
    get,
    path = "/linking_processor/status",
    tag = "Linking Processor",
    responses(
        (status = 200, description = "Current processor status and lane processing settings", body = ProcessorStatusResponse<LinkingProcessorStatus, LinkingLaneResponse>),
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
        core::linking_processor::get_processor_status(&state).await
    })
    .await
}

#[utoipa::path(
    post,
    path = "/linking_processor/status",
    tag = "Linking Processor",
    request_body = ProcessorStatusRequest<LinkingProcessorStatus>,
    responses(
        (status = 200, description = "Processor status and lane processing settings updated"),
        (status = 400, description = "Invalid status, processing mode or lane limit"),
        (status = 401, description = "Unauthorized - Invalid or missing admin API key"),
        (status = 500, description = "Internal server error"),
    ),
    security(("ApiKey" = [])),
)]
pub async fn set_processor_status(
    state: web::Data<AppState>,
    req: web::Json<LinkingProcessorStatusRequest>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(AdminApiAuth, &http_req, state, |state, _auth| async move {
        core::linking_processor::set_processor_status(state, req.into_inner()).await
    })
    .await
}

#[utoipa::path(
    post,
    path = "/linking_processor/{entry_id}/enqueue",
    tag = "Linking Processor",
    params(
        ("entry_id" = String, Path, description = "Entry ID to enqueue for linking")
    ),
    responses(
        (status = 200, description = "Entry linking status and data reset to pending for processing"),
        (status = 400, description = "Invalid entry linking status - only failed entries can be enqueued"),
        (status = 401, description = "Unauthorized - Invalid or missing JWT token"),
        (status = 403, description = "Forbidden - Missing transaction write permission"),
        (status = 404, description = "Entry not found or account does not belong to authenticated user's profile"),
        (status = 500, description = "Internal server error"),
    ),
    security(("Bearer" = [])),
)]
pub async fn enqueue_entry(
    state: web::Data<AppState>,
    path: web::Path<String>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(
        JwtAuth::basic(Permission::ProfileReconTransactionWrite),
        &http_req,
        state,
        |state, auth| async move {
            core::linking_processor::enqueue_entry(state, path.into_inner(), auth).await
        },
    )
    .await
}

#[utoipa::path(
    put,
    path = "/linking_processor/{entry_id}/void",
    tag = "Linking Processor",
    request_body = VoidLinkingRequest,
    params(("entry_id" = String, Path, description = "Physical entry ID")),
    description = "Voids pending or failed linking work without changing reconciliation or existing links. Coordinate with processing: this operation does not cancel in-flight work.",
    responses(
        (status = 200, description = "Entry linking voided"),
        (status = 400, description = "Entry linking is not voidable"),
        (status = 401, description = "Unauthorized - Invalid or missing JWT token"),
        (status = 403, description = "Forbidden - Missing transaction write permission"),
        (status = 404, description = "Entry not found or outside the authenticated profile"),
        (status = 500, description = "Internal server error"),
    ),
    security(("Bearer" = [])),
)]
pub async fn void_entry_linking(
    state: web::Data<AppState>,
    path: web::Path<String>,
    req: web::Json<VoidLinkingRequest>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(
        JwtAuth::basic(Permission::ProfileReconTransactionWrite),
        &http_req,
        state,
        |state, auth| async move {
            core::linking_processor::void_entry_linking(
                state,
                path.into_inner(),
                req.into_inner(),
                auth,
            )
            .await
        },
    )
    .await
}

#[utoipa::path(
    post,
    path = "/linking_processor/bulk_operations",
    tag = "Linking Processor",
    request_body = LinkingBulkOperationRequest,
    description = "Voids linking work selected by physical entry IDs or filters, including status and account. At most 500 matching entries, like staging-entry bulk operations; duplicate entries are processed once. Failed requires an explicit sub_status; pass multiple statuses to select multiple failure types. Coordinate with processing to avoid in-flight updates.",
    responses(
        (status = 200, description = "Per-entry bulk results", body = Vec<BulkOperationResultItem>),
        (status = 400, description = "Bulk record limit exceeded"),
        (status = 401, description = "Unauthorized - Invalid or missing JWT token"),
        (status = 403, description = "Forbidden - Missing transaction write permission"),
        (status = 500, description = "Internal server error"),
    ),
    security(("Bearer" = [])),
)]
pub async fn execute_linking_bulk_operations(
    state: web::Data<AppState>,
    req: web::Json<LinkingBulkOperationRequest>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(
        JwtAuth::basic(Permission::ProfileReconTransactionWrite),
        &http_req,
        state,
        |state, auth| async move {
            core::bulk_operations::execute_linking_bulk_operation(state, req.into_inner(), auth)
                .await
        },
    )
    .await
}

#[utoipa::path(
    post,
    path = "/linking_processor/{entry_id}/process",
    tag = "Linking Processor",
    params(
        ("entry_id" = String, Path, description = "Physical entry ID to process inline")
    ),
    responses(
        (status = 200, description = "Linking completed or a processing failure was recorded", body = LinkingTriggerResponse),
        (status = 400, description = "Only entries pending linking can be processed"),
        (status = 401, description = "Unauthorized - Invalid or missing admin API key"),
        (status = 404, description = "Entry not found"),
        (status = 500, description = "Internal server error"),
    ),
    security(("ApiKey" = [])),
)]
pub async fn process_entry(
    state: web::Data<AppState>,
    path: web::Path<String>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(AdminApiAuth, &http_req, state, |state, _auth| async move {
        Box::pin(core::linking_processor::process_entry(
            state,
            path.into_inner(),
        ))
        .await
    })
    .await
}
