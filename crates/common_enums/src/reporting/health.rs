use utoipa::ToSchema;

/// Dependencies that the reporting service's `/health/deep` checks.
#[derive(
    Clone,
    Copy,
    Debug,
    Eq,
    Hash,
    PartialEq,
    serde::Deserialize,
    serde::Serialize,
    strum::Display,
    strum::EnumIter,
    ToSchema,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum HealthComponent {
    Database,
}

/// Result of checking one dependency.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize, ToSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ComponentHealth {
    Healthy {
        component: HealthComponent,
    },
    Unhealthy {
        component: HealthComponent,
        error: String,
    },
}
