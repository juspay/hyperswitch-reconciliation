use common_enums::DieselEntryLinkingStatus;
use serde::{Deserialize, Serialize};
use strum::{EnumIter, IntoEnumIterator};
use utoipa::ToSchema;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize, ToSchema, strum::Display,
)]
#[serde(tag = "status", content = "sub_status", rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum DomainEntryLinkingStatus {
    Pending,
    Processed,
    Void,
    Failed(EntryLinkingFailureData),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize, EnumIter, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EntryLinkingFailureData {
    Expected,
    InternalError,
    NoTransformationConfigFound,
    NoLinkConfigFound,
    MissingSearchIdentifierValue,
    MultiplePostedLinksFound,
}

impl From<DomainEntryLinkingStatus> for DieselEntryLinkingStatus {
    fn from(value: DomainEntryLinkingStatus) -> Self {
        match value {
            DomainEntryLinkingStatus::Pending => Self::Pending,
            DomainEntryLinkingStatus::Processed => Self::Processed,
            DomainEntryLinkingStatus::Void => Self::Void,
            DomainEntryLinkingStatus::Failed(reason) => match reason {
                EntryLinkingFailureData::Expected => Self::FailedExpectedEntry,
                EntryLinkingFailureData::InternalError => Self::FailedInternalError,
                EntryLinkingFailureData::NoTransformationConfigFound => {
                    Self::FailedNoTransformationConfigFound
                }
                EntryLinkingFailureData::NoLinkConfigFound => Self::FailedNoLinkConfigFound,
                EntryLinkingFailureData::MissingSearchIdentifierValue => {
                    Self::FailedMissingSearchIdentifierValue
                }
                EntryLinkingFailureData::MultiplePostedLinksFound => {
                    Self::FailedMultiplePostedLinksFound
                }
            },
        }
    }
}

impl From<DieselEntryLinkingStatus> for DomainEntryLinkingStatus {
    fn from(value: DieselEntryLinkingStatus) -> Self {
        match value {
            DieselEntryLinkingStatus::Pending => Self::Pending,
            DieselEntryLinkingStatus::Processed => Self::Processed,
            DieselEntryLinkingStatus::Void => Self::Void,
            DieselEntryLinkingStatus::FailedExpectedEntry => {
                Self::Failed(EntryLinkingFailureData::Expected)
            }
            DieselEntryLinkingStatus::FailedInternalError => {
                Self::Failed(EntryLinkingFailureData::InternalError)
            }
            DieselEntryLinkingStatus::FailedNoTransformationConfigFound => {
                Self::Failed(EntryLinkingFailureData::NoTransformationConfigFound)
            }
            DieselEntryLinkingStatus::FailedNoLinkConfigFound => {
                Self::Failed(EntryLinkingFailureData::NoLinkConfigFound)
            }
            DieselEntryLinkingStatus::FailedMissingSearchIdentifierValue => {
                Self::Failed(EntryLinkingFailureData::MissingSearchIdentifierValue)
            }
            DieselEntryLinkingStatus::FailedMultiplePostedLinksFound => {
                Self::Failed(EntryLinkingFailureData::MultiplePostedLinksFound)
            }
        }
    }
}

impl DomainEntryLinkingStatus {
    pub fn iter() -> impl Iterator<Item = Self> {
        DieselEntryLinkingStatus::iter().map(Self::from)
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
