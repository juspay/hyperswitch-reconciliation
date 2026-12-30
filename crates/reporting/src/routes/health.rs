use actix_web::{web, HttpRequest, Responder};
use api_models::health::{ComponentHealth, DeepHealthResponse};
use common_enums::reporting::health::ReportingHealthComponent;
use utoipa::OpenApi;

use super::AppState;
use crate::{
    core,
    services::{api, auth::NoAuth},
};

#[derive(OpenApi)]
#[openapi(
    paths(get_health, get_deep_health),
    components(schemas(
        DeepHealthResponse<ReportingHealthComponent>,
        ComponentHealth<ReportingHealthComponent>,
        ReportingHealthComponent,
    )),
    tags((name = "Health", description = "Health check endpoints")),
)]
pub struct HealthApi;

#[utoipa::path(
    get,
    path = "/health",
    tag = "Health",
    responses(
        (status = 200, description = "Service is up", body = String),
    ),
)]
pub async fn get_health(state: web::Data<AppState>, req: HttpRequest) -> impl Responder {
    api::server_wrap(NoAuth, &req, state, |_, _| core::health::health_check()).await
}

#[utoipa::path(
    get,
    path = "/health/deep",
    tag = "Health",
    responses(
        (status = 200, description = "All dependencies are healthy", body = DeepHealthResponse<ReportingHealthComponent>),
        (status = 503, description = "At least one dependency is unhealthy", body = DeepHealthResponse<ReportingHealthComponent>),
    ),
)]
pub async fn get_deep_health(state: web::Data<AppState>, req: HttpRequest) -> impl Responder {
    api::server_wrap(NoAuth, &req, state, |state, _| {
        core::health::deep_health_check(state)
    })
    .await
}
