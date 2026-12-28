use std::time::Duration;

use api_models::health::ComponentHealth;
use common_enums::ReconHealthComponent;
use error_stack::{Report, ResultExt};
use external_services::RedisConnectionError;
use recon_env::logging;

use crate::{errors::health::HealthCheckError, routes::AppState};

const CHECK_TIMEOUT: Duration = Duration::from_secs(5);

pub async fn check(
    state: &AppState,
    component: ReconHealthComponent,
) -> ComponentHealth<ReconHealthComponent> {
    let health_check = async {
        match component {
            ReconHealthComponent::Database => state
                .store
                .health_check()
                .await
                .change_context(HealthCheckError::DatabaseUnreachable),
            ReconHealthComponent::Redis => {
                state.store.redis_health_check().await.map_err(|report| {
                    let context = match report.current_context() {
                        RedisConnectionError::NotConfigured => HealthCheckError::RedisNotConfigured,
                        _ => HealthCheckError::RedisUnreachable,
                    };
                    report.change_context(context)
                })
            }
            ReconHealthComponent::Encryption => state
                .encryption_client
                .health_check()
                .await
                .change_context(HealthCheckError::EncryptionUnreachable),
            ReconHealthComponent::UserClient => state
                .user_client
                .health_check()
                .await
                .change_context(HealthCheckError::UserClientUnreachable),
            // An admin-stopped processor is still healthy; its run state is on the status API.
            ReconHealthComponent::ReconProcessor => {
                if state.recon_processor.processor_is_alive() {
                    Ok(())
                } else {
                    Err(Report::new(HealthCheckError::ProcessorNotAlive))
                }
            }
            ReconHealthComponent::LinkingProcessor => {
                if state.linking_processor_status.receiver_count() > 0 {
                    Ok(())
                } else {
                    Err(Report::new(HealthCheckError::ProcessorNotAlive))
                }
            }
            ReconHealthComponent::FlowProcessor => {
                if state.flow_processor_status.receiver_count() > 0 {
                    Ok(())
                } else {
                    Err(Report::new(HealthCheckError::ProcessorNotAlive))
                }
            }
        }
    };

    let result = tokio::time::timeout(CHECK_TIMEOUT, health_check)
        .await
        .unwrap_or_else(|_| Err(Report::new(HealthCheckError::TimedOut)));

    match result {
        Ok(()) => ComponentHealth::Healthy { component },
        Err(report)
            if matches!(
                report.current_context(),
                HealthCheckError::RedisNotConfigured
            ) =>
        {
            ComponentHealth::NotConfigured { component }
        }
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
