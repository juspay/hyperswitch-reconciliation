use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Result of checking one dependency. `T` is the service's component enum.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ComponentHealth<T> {
    Healthy {
        component: T,
    },
    Unhealthy {
        component: T,
        error: String,
    },
    /// An optional dependency is not configured and was not checked.
    NotConfigured {
        component: T,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DeepHealthResponse<T> {
    pub components: Vec<ComponentHealth<T>>,
}

impl<T> DeepHealthResponse<T> {
    pub fn is_healthy(&self) -> bool {
        self.components.iter().all(|health| match health {
            ComponentHealth::Healthy { .. } | ComponentHealth::NotConfigured { .. } => true,
            ComponentHealth::Unhealthy { .. } => false,
        })
    }
}
