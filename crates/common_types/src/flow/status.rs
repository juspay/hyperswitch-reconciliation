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
    Void,
    Failed(EntryLinkFlowFailureData),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize, EnumIter, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EntryLinkFlowFailureData {
    InternalError,
    NoFlowConfigFound,
}

impl From<DomainEntryLinkFlowStatus> for DieselEntryLinkFlowStatus {
    fn from(value: DomainEntryLinkFlowStatus) -> Self {
        match value {
            DomainEntryLinkFlowStatus::Pending => Self::Pending,
            DomainEntryLinkFlowStatus::Processed => Self::Processed,
            DomainEntryLinkFlowStatus::Void => Self::Void,
            DomainEntryLinkFlowStatus::Failed(reason) => match reason {
                EntryLinkFlowFailureData::InternalError => Self::FailedInternalError,
                EntryLinkFlowFailureData::NoFlowConfigFound => Self::FailedNoFlowConfigFound,
            },
        }
    }
}

impl From<DieselEntryLinkFlowStatus> for DomainEntryLinkFlowStatus {
    fn from(value: DieselEntryLinkFlowStatus) -> Self {
        match value {
            DieselEntryLinkFlowStatus::Pending => Self::Pending,
            DieselEntryLinkFlowStatus::Processed => Self::Processed,
            DieselEntryLinkFlowStatus::Void => Self::Void,
            DieselEntryLinkFlowStatus::FailedInternalError => {
                Self::Failed(EntryLinkFlowFailureData::InternalError)
            }
            DieselEntryLinkFlowStatus::FailedNoFlowConfigFound => {
                Self::Failed(EntryLinkFlowFailureData::NoFlowConfigFound)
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
            Self::Pending | Self::Processed | Self::Void => false,
            Self::Failed(_) => true,
        }
    }

    pub fn is_voidable(&self) -> bool {
        match self {
            Self::Pending | Self::Failed(_) => true,
            Self::Processed | Self::Void => false,
        }
    }
}
