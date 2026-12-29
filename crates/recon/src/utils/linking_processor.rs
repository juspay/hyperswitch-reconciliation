use api_models::linking_processor::{
    ApiEntryLinkingStatus, ApiListLinkingEntriesFilters, LinkingLaneResponse,
};
use common_enums::{DieselEntryLinkingStatus, LinkingProcessorStatus};
use common_types::entry_linking::{
    status::DomainEntryLinkingStatus, LinkingProcessingErrorType, LinkingProcessingErrorTypeV1,
    ListLinkingEntriesFilters,
};

use crate::{
    domain::{
        lane_processor::processor_settings::ProcessorStatus,
        linking_processor::{lanes::LinkingLane, LinkingProcessingError},
    },
    types::transformers::ForeignFrom,
};

pub trait ApiEntryLinkingStatusExt {
    fn to_domain_status(self) -> DomainEntryLinkingStatus;
}

impl ApiEntryLinkingStatusExt for ApiEntryLinkingStatus {
    fn to_domain_status(self) -> DomainEntryLinkingStatus {
        match self {
            Self::Pending => DomainEntryLinkingStatus::Pending,
            Self::Processed => DomainEntryLinkingStatus::Processed,
            Self::Void => DomainEntryLinkingStatus::Void,
            Self::Failed(data) => DomainEntryLinkingStatus::Failed(data),
        }
    }
}

impl ForeignFrom<ApiListLinkingEntriesFilters> for ListLinkingEntriesFilters {
    fn foreign_from(value: ApiListLinkingEntriesFilters) -> Self {
        Self {
            linking_status: value.status.map(|statuses| {
                statuses
                    .into_iter()
                    .map(ApiEntryLinkingStatus::to_domain_status)
                    .map(DieselEntryLinkingStatus::from)
                    .collect()
            }),
            account_id: value.account_id,
        }
    }
}

impl From<LinkingProcessorStatus> for ProcessorStatus {
    fn from(status: LinkingProcessorStatus) -> Self {
        match status {
            LinkingProcessorStatus::Running => Self::Running,
            LinkingProcessorStatus::Stopped => Self::Stopped,
        }
    }
}

impl From<ProcessorStatus> for LinkingProcessorStatus {
    fn from(status: ProcessorStatus) -> Self {
        match status {
            ProcessorStatus::Running => Self::Running,
            ProcessorStatus::Stopped => Self::Stopped,
        }
    }
}

impl From<LinkingLane> for LinkingLaneResponse {
    fn from(lane: LinkingLane) -> Self {
        Self {
            account_id: lane.account_id,
        }
    }
}

impl From<LinkingProcessingError> for LinkingProcessingErrorType {
    fn from(error: LinkingProcessingError) -> Self {
        Self::V1(match error {
            LinkingProcessingError::Expected => LinkingProcessingErrorTypeV1::Expected,
            LinkingProcessingError::InternalError(message) => {
                LinkingProcessingErrorTypeV1::InternalError { message }
            }
            LinkingProcessingError::DatabaseError => LinkingProcessingErrorTypeV1::InternalError {
                message: error.to_string(),
            },
            LinkingProcessingError::NoTransformationConfigFound => {
                LinkingProcessingErrorTypeV1::NoTransformationConfigFound
            }
            LinkingProcessingError::NoLinkConfigFound => {
                LinkingProcessingErrorTypeV1::NoLinkConfigFound
            }
            LinkingProcessingError::MissingSearchIdentifierValue(missing_field) => {
                LinkingProcessingErrorTypeV1::MissingSearchIdentifierValue { missing_field }
            }
            LinkingProcessingError::MultiplePostedLinksFound => {
                LinkingProcessingErrorTypeV1::MultiplePostedLinksFound
            }
        })
    }
}

#[macro_export]
macro_rules! process_linking_or_fail {
    ($operation:expr, $state:expr, $entry:expr) => {
        match $operation.await {
            Ok(value) => value,
            Err(processing_error) => {
                let reason = $crate::domain::linking_processor::process_linking_error_context(
                    $state,
                    processing_error,
                    $entry,
                )
                .await?;
                return Ok(
                    ::api_models::linking_processor::LinkingTriggerResponse::Failure(reason),
                );
            }
        }
    };
}
