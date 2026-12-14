use api_models::health::{ComponentHealth, DeepHealthResponse};
use common_enums::reporting::health::ReportingHealthComponent;
use pretty_assertions::assert_eq;
use strum::IntoEnumIterator;

use crate::common::TestApp;

#[actix_web::test]
async fn health_check_works() {
    let app = TestApp::new().await;

    let response = app.get("/health").await;

    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.unwrap(), "OK");
}

#[actix_web::test]
async fn deep_health_reports_database_healthy() {
    let app = TestApp::new().await;

    let response = app.get("/health/deep").await;

    assert_eq!(response.status(), 200);
    let body: DeepHealthResponse<ReportingHealthComponent> = response.json().await.unwrap();
    assert_eq!(
        body.components,
        ReportingHealthComponent::iter()
            .map(|component| ComponentHealth::Healthy { component })
            .collect::<Vec<_>>()
    );
}

#[actix_web::test]
async fn openapi_spec_lists_health_paths() {
    let app = TestApp::new().await;

    let response = app.get("/api_docs/openapi.json").await;

    assert_eq!(response.status(), 200);
    let spec: serde_json::Value = response.json().await.unwrap();
    let paths = spec
        .get("paths")
        .and_then(serde_json::Value::as_object)
        .expect("spec has no paths");
    assert!(paths.contains_key("/health"));
    assert!(paths.contains_key("/health/deep"));
}
