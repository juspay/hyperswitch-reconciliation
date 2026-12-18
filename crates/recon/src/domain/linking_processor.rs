use api_models::linking_processor::LinkingTriggerResponse;
use common_enums::{EntryLinkSide, EntryStatus};
use common_types::entry_linking::{
    EntryLinkingData, EntryLinkingDataV1, LinkingFailureData, LinkingFailureDataV1,
};
use common_types::metadata_schema::ProcessingModeProvider;
use common_types::recon_rule::entry_field::EntryField;
use common_utils::encryption::Encryption;
use diesel_models::search_entry_link_key::{SearchEntryLinkKey, SearchEntryLinkKeyNew};
use diesel_models::{
    entry::{Entry as DieselEntry, EntryUpdate},
    entry_link::EntryLinkNew,
};
use error_stack::{Report, ResultExt};
use masking::Secret;
use recon_domain_models::{
    behaviour::ReverseConversion, entry::DomainEntry, transaction::DomainTransaction,
};
use recon_env::logging;
use thiserror::Error;

use storage_impl::{
    metadata_schema::MetadataSchemaReadInterface,
    search_entry_link_key::SearchEntryLinkSearchCriteria, transaction::TransactionReadInterface,
    transformation::TransformationConfigReadInterface,
};

use crate::{
    errors::linking_processor::{LinkingProcessorError, LinkingProcessorResult},
    process_linking_or_fail,
    routes::AppState,
};

pub mod implementations;
pub mod link_orchestration;

#[derive(Debug, Clone, Error)]
pub enum LinkingProcessingError {
    #[error("Expected entries cannot be linked")]
    Expected,

    #[error("Internal error: {0}")]
    InternalError(String),

    #[error("Missing transformation config id")]
    NoTransformationConfigFound,

    #[error("Database error occurred")]
    DatabaseError,

    #[error("No Link Config found for processing")]
    NoLinkConfigFound,

    #[error("Missing search identifier value for field: {0}")]
    MissingSearchIdentifierValue(EntryField),

    #[error("Multiple Posted links found")]
    MultiplePostedLinksFound,
}

type LinkProcessingResult<T> = Result<T, Report<LinkingProcessingError>>;

pub async fn process_entry_linking_core(
    state: &AppState,
    entry: DieselEntry,
) -> LinkingProcessorResult<LinkingTriggerResponse> {
    process_linking_or_fail!(
        async {
            if entry.status == EntryStatus::Expected {
                Err(Report::new(LinkingProcessingError::Expected))
            } else {
                Ok(())
            }
        },
        state,
        &entry
    );

    let merchant_encryptor = state
        .encryption_client
        .get_encryptor_for_merchant(entry.merchant_id.clone());

    use recon_env::probe::timed;
    let domain_entry: DomainEntry = process_linking_or_fail!(
        async {
            timed("linking 1 decrypt entry", entry
                .clone()
                .convert_back(&merchant_encryptor))
                .await
                .change_context(LinkingProcessingError::InternalError(
                    "Failed to decrypt entry".to_string(),
                ))
        },
        state,
        &entry
    );

    let transaction = timed("linking 2 find transaction", state
        .store
        .find_transaction_by_transaction_id_and_version(
            &domain_entry.transaction_id,
            domain_entry.version,
        ))
        .await
        .change_context(LinkingProcessorError::InternalServerError)?;

    let domain_transaction: DomainTransaction = timed("linking 3 decrypt transaction", transaction
        .convert_back(&merchant_encryptor))
        .await
        .change_context(LinkingProcessorError::InternalServerError)?;

    let transformation_config = match domain_entry.transformation_id.clone() {
        Some(config_id) => timed("linking 4 find transformation config", state
            .store
            .find_transformation_config_by_id_and_profile_id(
                &config_id,
                &domain_transaction.profile_id,
            ))
            .await
            .change_context(LinkingProcessorError::InternalServerError)?,
        None => {
            let reason = process_linking_error_context(
                state,
                Report::new(LinkingProcessingError::NoTransformationConfigFound),
                &entry,
            )
            .await?;
            return Ok(LinkingTriggerResponse::Failure(reason));
        }
    };

    let metadata_schema = timed("linking 5 find metadata schema", state
        .store
        .find_metadata_schema_by_id_and_profile_id(
            &transformation_config.metadata_schema_id,
            &domain_transaction.profile_id,
        ))
        .await
        .change_context(LinkingProcessorError::InternalServerError)?;

    let link_processing_context = process_linking_or_fail!(
        async {
            timed("linking 6 link orchestration", link_orchestration::link_orchestration(
                state,
                &domain_entry,
                domain_transaction,
                metadata_schema
                    .schema_data
                    .get_processing_mode()
                    .get_entry_linking_side(),
            ))
            .await
        },
        state,
        &entry
    );

    let entry_link_context = process_linking_or_fail!(
        async {
            timed("linking 7 create context", link_processing_context
                .link_config
                .create_context(state, domain_entry, link_processing_context.entry_link_side))
                .await
        },
        state,
        &entry
    );

    process_linking_or_fail!(
        async {
            timed("linking 8 write", link_processing_context
                .link_config
                .process_context(state, entry_link_context))
                .await
        },
        state,
        &entry
    );

    Ok(LinkingTriggerResponse::Success)
}

pub async fn process_linking_error_context(
    state: &AppState,
    error: Report<LinkingProcessingError>,
    entry: &DieselEntry,
) -> LinkingProcessorResult<String> {
    let _timer = recon_env::probe::timer(format!("linking 0 failure write ({:?})", error.current_context()).split(|c| c == '(').take(2).collect::<Vec<_>>().join("("));
    logging::error!("Linking failed for entry {}: {:?}", &entry.id, error);

    let linking_data = EntryLinkingData::V1(EntryLinkingDataV1::Failed(LinkingFailureData::V1(
        LinkingFailureDataV1 {
            error_type: error.current_context().clone().into(),
        },
    )));

    let conn = state
        .store
        .write_conn()
        .await
        .change_context(LinkingProcessorError::InternalServerError)?;

    DieselEntry::update_by_id(
        &conn,
        &entry.id,
        EntryUpdate::LinkingUpdate { data: linking_data }.into(),
    )
    .await
    .change_context(LinkingProcessorError::InternalServerError)?;

    Ok(error.to_string())
}

pub enum EntryLinkContext {
    UnLinked {
        entry_link_key_new: SearchEntryLinkKeyNew,
    },
    Linked {
        entry_link_key: SearchEntryLinkKeyNew,
        new_entry_links: Vec<EntryLinkNew>,
        matching_link_key_ids: Vec<String>,
    },
    PostedLinked {
        entry_link_key: SearchEntryLinkKeyNew,
        new_entry_link: EntryLinkNew,
        matched_link_key_id: String,
    },
}

pub trait LinkingProcessor {
    async fn create_context(
        &self,
        state: &AppState,
        domain_entry: DomainEntry,
        entry_link_side: EntryLinkSide,
    ) -> LinkProcessingResult<EntryLinkContext>;

    fn create_posted_context(
        &self,
        domain_entry: &DomainEntry,
        entry_link_side: EntryLinkSide,
        matching_entry_link_keys: Vec<SearchEntryLinkKey>,
        encrypted_value: Encryption,
        hashed_value: Secret<String>,
    ) -> LinkProcessingResult<EntryLinkContext>;

    fn create_non_posted_context(
        &self,
        domain_entry: &DomainEntry,
        entry_link_side: EntryLinkSide,
        matching_entry_link_keys: Vec<SearchEntryLinkKey>,
        encrypted_value: Encryption,
        hashed_value: Secret<String>,
    ) -> LinkProcessingResult<EntryLinkContext>;

    fn get_search_criteria(
        &self,
        domain_entry: &DomainEntry,
        entry_link_side: &EntryLinkSide,
        hashed_value: Secret<String>,
    ) -> SearchEntryLinkSearchCriteria;

    async fn process_context(
        &self,
        state: &AppState,
        context: EntryLinkContext,
    ) -> LinkProcessingResult<SearchEntryLinkKey>;
}
