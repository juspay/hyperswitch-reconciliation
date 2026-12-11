use common_enums::DieselEntryLinkFlowStatus;
use serde::{Deserialize, Serialize};
use strum::{EnumIter, IntoEnumIterator};
use utoipa::ToSchema;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize, ToSchema, strum::Display,
)]
#[serde(tag = "status", content = "sub_status", rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum DomainEntryLinkFlowStatus {
    Pending,
    Processed,
    Failed(EntryLinkFlowFailureReason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize, EnumIter, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EntryLinkFlowFailureReason {
    InternalError,
    NoFlowConfigFound,
}

impl From<DomainEntryLinkFlowStatus> for DieselEntryLinkFlowStatus {
    fn from(value: DomainEntryLinkFlowStatus) -> Self {
        match value {
            DomainEntryLinkFlowStatus::Pending => Self::Pending,
            DomainEntryLinkFlowStatus::Processed => Self::Processed,
            DomainEntryLinkFlowStatus::Failed(reason) => match reason {
                EntryLinkFlowFailureReason::InternalError => Self::FailedInternalError,
                EntryLinkFlowFailureReason::NoFlowConfigFound => Self::FailedNoFlowConfigFound,
            },
        }
    }
}

impl From<DieselEntryLinkFlowStatus> for DomainEntryLinkFlowStatus {
    fn from(value: DieselEntryLinkFlowStatus) -> Self {
        match value {
            DieselEntryLinkFlowStatus::Pending => Self::Pending,
            DieselEntryLinkFlowStatus::Processed => Self::Processed,
            DieselEntryLinkFlowStatus::FailedInternalError => {
                Self::Failed(EntryLinkFlowFailureReason::InternalError)
            }
            DieselEntryLinkFlowStatus::FailedNoFlowConfigFound => {
                Self::Failed(EntryLinkFlowFailureReason::NoFlowConfigFound)
            }
        }
    }
}

impl DomainEntryLinkFlowStatus {
    pub fn iter() -> impl Iterator<Item = Self> {
        DieselEntryLinkFlowStatus::iter().map(Self::from)
    }

    pub fn is_enqueuable(&self) -> bool {
        match self {
            Self::Pending | Self::Processed => false,
            Self::Failed(_) => true,
        }
    }
}
