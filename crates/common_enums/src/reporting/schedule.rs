use utoipa::ToSchema;

/// Status of one report run. `Discarded` marks a version replaced by a newer one.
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
    strum::EnumString,
    strum::EnumIter,
    strum::VariantNames,
    ToSchema,
)]
#[recon_derive::diesel_enum(storage_type = "text")]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum ReportRunStatus {
    GenerationPending,
    GenerationProcessing,
    GenerationProcessed,
    GenerationFailed,
    DeliveryPending,
    DeliveryProcessing,
    DeliveryProcessed,
    DeliveryFailed,
    Discarded,
}
