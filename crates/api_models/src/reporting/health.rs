use common_enums::reporting::health::ComponentHealth;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DeepHealthResponse {
    pub components: Vec<ComponentHealth>,
}

impl DeepHealthResponse {
    pub fn is_healthy(&self) -> bool {
        self.components
            .iter()
            .all(|health| matches!(health, ComponentHealth::Healthy { .. }))
    }
}
