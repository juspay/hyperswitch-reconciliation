use actix_web::{web, HttpRequest, Responder};
use api_models::{
    bulk_operations::{
        BulkOperationResultItem, FlowBulkAction, FlowBulkOperationRequest, FlowBulkSelection,
    },
    flow_processor::{
        ApiEntryLinkFlowStatus, ApiListFlowEntryLinksFilters, FlowLaneResponse,
        FlowProcessorStatusRequest, FlowTriggerResponse, VoidFlowRequest,
    },
    lane_processor::{ProcessorStatusRequest, ProcessorStatusResponse},
};
use common_enums::FlowProcessorStatus;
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
    paths(get_processor_status, set_processor_status, enqueue_entry_link, process_entry_link, void_entry_link_flow, execute_flow_bulk_operations),
    components(
        schemas(
            ProcessorStatusResponse<FlowProcessorStatus, FlowLaneResponse>,
            FlowLaneResponse,
            ProcessorStatusRequest<FlowProcessorStatus>,
            FlowTriggerResponse,
            VoidFlowRequest,
            FlowBulkOperationRequest,
            FlowBulkAction,
            FlowBulkSelection,
            ApiEntryLinkFlowStatus,
            ApiListFlowEntryLinksFilters,
            BulkOperationResultItem,
        )
    ),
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
        (status = 200, description = "Current processor status and lane processing settings", body = ProcessorStatusResponse<FlowProcessorStatus, FlowLaneResponse>),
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
    request_body = ProcessorStatusRequest<FlowProcessorStatus>,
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
    req: web::Json<FlowProcessorStatusRequest>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(AdminApiAuth, &http_req, state, |state, _auth| async move {
        core::flow_processor::set_processor_status(state, req.into_inner()).await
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
        JwtAuth::basic(Permission::ProfileReconTransactionWrite),
        &http_req,
        state,
        |state, auth| async move {
            core::flow_processor::enqueue_entry_link(state, path.into_inner(), auth).await
        },
    )
    .await
}

#[utoipa::path(
    put,
    path = "/flow_processor/{entry_link_id}/void",
    tag = "Flow Processor",
    request_body = VoidFlowRequest,
    params(("entry_link_id" = String, Path, description = "Physical entry-link ID")),
    description = "Voids pending or failed flow processing without removing links or stored paths. The link remains an edge for other refreshes. Coordinate with processing: this operation does not cancel in-flight work.",
    responses(
        (status = 200, description = "Entry link flow processing voided"),
        (status = 400, description = "Entry link flow processing is not voidable"),
        (status = 401, description = "Unauthorized - Invalid or missing JWT token"),
        (status = 403, description = "Forbidden - Missing transaction write permission"),
        (status = 404, description = "Entry link not found or outside the authenticated profile"),
        (status = 500, description = "Internal server error"),
    ),
    security(("Bearer" = [])),
)]
pub async fn void_entry_link_flow(
    state: web::Data<AppState>,
    path: web::Path<String>,
    req: web::Json<VoidFlowRequest>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(
        JwtAuth::basic(Permission::ProfileReconTransactionWrite),
        &http_req,
        state,
        |state, auth| async move {
            core::flow_processor::void_entry_link_flow(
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
    path = "/flow_processor/bulk_operations",
    tag = "Flow Processor",
    request_body = FlowBulkOperationRequest,
    description = "Voids flow processing selected by physical entry-link IDs or filters, including status and link config. At most 500 matching entry links, like staging-entry bulk operations; duplicates are processed once. Failed requires an explicit sub_status; pass multiple statuses to select multiple failure types. Coordinate with processing to avoid in-flight updates.",
    responses(
        (status = 200, description = "Per-entry-link bulk results", body = Vec<BulkOperationResultItem>),
        (status = 400, description = "Bulk record limit exceeded"),
        (status = 401, description = "Unauthorized - Invalid or missing JWT token"),
        (status = 403, description = "Forbidden - Missing transaction write permission"),
        (status = 500, description = "Internal server error"),
    ),
    security(("Bearer" = [])),
)]
pub async fn execute_flow_bulk_operations(
    state: web::Data<AppState>,
    req: web::Json<FlowBulkOperationRequest>,
    http_req: HttpRequest,
) -> impl Responder {
    api::server_wrap(
        JwtAuth::basic(Permission::ProfileReconTransactionWrite),
        &http_req,
        state,
        |state, auth| async move {
            core::bulk_operations::execute_flow_bulk_operation(state, req.into_inner(), auth).await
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
