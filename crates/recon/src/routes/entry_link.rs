use actix_web::{web, HttpRequest, Responder};
use api_models::entry_link::GetEntryLinkResponse;
use utoipa::OpenApi;

use super::AppState;
use crate::{
    core,
    services::{api, auth::AdminApiAuth},
};

#[derive(OpenApi)]
#[openapi(
    paths(get_entry_link_by_id),
    components(schemas(GetEntryLinkResponse)),
    tags((name = "Entry Links", description = "Entry link read endpoints")),
)]
pub struct EntryLinkApi;

#[utoipa::path(
    get,
    path = "/entry_link/{entry_link_id}",
    tag = "Entry Links",
    params(("entry_link_id" = String, Path, description = "Entry link ID")),
    responses(
        (status = 200, description = "Entry link retrieved successfully", body = GetEntryLinkResponse),
        (status = 401, description = "Unauthorized - Invalid or missing admin API key"),
        (status = 404, description = "Entry link not found"),
        (status = 500, description = "Internal server error"),
    ),
    security(("ApiKey" = [])),
)]
pub async fn get_entry_link_by_id(
    state: web::Data<AppState>,
    path: web::Path<String>,
    http_req: HttpRequest,
) -> impl Responder {
    let entry_link_id = path.into_inner();
    api::server_wrap(AdminApiAuth, &http_req, state, |state, _auth| async move {
        core::entry_link::get_entry_link_by_id(&state, &entry_link_id).await
    })
    .await
}
