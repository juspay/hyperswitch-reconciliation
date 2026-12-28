use actix_web::http::StatusCode;
use api_models::health::DeepHealthResponse;
use common_enums::ReconHealthComponent;
use external_services::RedisConfig;
use strum::IntoEnumIterator;

use crate::{
    domain::health,
    routes::AppState,
    types::{ApplicationResponse, ReconResponse},
};

pub async fn health_check() -> ReconResponse<()> {
    Ok(ApplicationResponse::TextPlain("OK".to_string()))
}

pub async fn deep_health_check(
    state: AppState,
) -> ReconResponse<DeepHealthResponse<ReconHealthComponent>> {
    let redis_enabled = !matches!(state.config.redis.get_inner(), RedisConfig::Noop);
    let components = futures::future::join_all(
        ReconHealthComponent::iter()
            .filter(|component| redis_enabled || *component != ReconHealthComponent::Redis)
            .map(|component| health::check(&state, component)),
    )
    .await;
    let response = DeepHealthResponse { components };

    let status = if response.is_healthy() {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };

    Ok(ApplicationResponse::Json {
        data: response,
        status,
    })
}
