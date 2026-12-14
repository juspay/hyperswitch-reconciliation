use std::time::Duration;

use api_models::health::ComponentHealth;
use common_enums::reporting::health::ReportingHealthComponent;
use error_stack::{Report, ResultExt};
use recon_env::logging;

use crate::{errors::health::HealthCheckError, routes::AppState};

const CHECK_TIMEOUT: Duration = Duration::from_secs(5);

pub async fn check(
    state: &AppState,
    component: ReportingHealthComponent,
) -> ComponentHealth<ReportingHealthComponent> {
    let health_check = async {
        match component {
            ReportingHealthComponent::Database => state
                .store
                .health_check()
                .await
                .change_context(HealthCheckError::DatabaseUnreachable),
        }
    };

    let result = tokio::time::timeout(CHECK_TIMEOUT, health_check)
        .await
        .unwrap_or_else(|_| Err(Report::new(HealthCheckError::TimedOut)));

    match result {
        Ok(()) => ComponentHealth::Healthy { component },
        Err(report) => {
            // The full report (hosts, URLs) is logged; the response carries only the message
            logging::error!(%component, error = ?report, "Deep health check failed");
            ComponentHealth::Unhealthy {
                component,
                error: report.current_context().to_string(),
            }
        }
    }
}
