use api_models::recon_engine::ReconTriggerResponse;
use common_enums::{BalanceDirection, Currency};
use common_types::{
    entry::FieldMismatchDetail,
    recon_rule::entry_field::EntryField,
    staging_entry::{ManualReviewData, ManualReviewDataV1, StagingEntryData, StagingEntryDataV2},
    units::MinorUnit,
};
use diesel_models::connection::WriteConnection;
use diesel_models::{
    errors::DatabaseError,
    staging_entry::{
        StagingEntry as DieselStagingEntry, StagingEntryNew, StagingEntryUpdate,
        StagingEntryVersionUpdate,
    },
};
use error_stack::{Report, ResultExt};
use recon_domain_models::{
    behaviour::ReverseConversion, staging_entry::DomainStagingEntry, transaction::DomainTransaction,
};
use recon_env::logging;
use storage_impl::{
    metadata_schema::MetadataSchemaReadInterface, transformation::TransformationConfigReadInterface,
};
use thiserror::Error;

use crate::{
    domain::recon_engine::{
        flows::ReconStrategyExt,
        process_duplicate::check_for_duplicate,
        rule_orchestration::{ProcessingDecision, ProcessingDecisionOutput},
    },
    errors::{conversions::StorageErrorExt, ReconEngineError, ReconEngineResult},
    process_or_fail,
    routes::AppState,
    utils::transaction::TransactionExt,
};

pub mod flows;
pub mod implementations;
pub mod process_duplicate;
pub mod rule_orchestration;
pub mod utils;

#[derive(Debug, Clone, Error)]
pub enum ProcessingError {
    #[error("No rules found for processing")]
    NoRulesFound,

    #[error("Missing search identifier value: {0}")]
    MissingSearchIdentifierValue(EntryField),

    #[error("Missing match field: {0}")]
    MissingMatchField(EntryField),

    #[error("Database error occurred")]
    DatabaseError,

    #[error("Staging entry currency mismatch: staging entry has {staging_currency:?} but account has {account_currency:?}")]
    StagingEntryCurrencyMismatch {
        staging_currency: Currency,
        account_currency: Currency,
    },

    #[error("No expectation entry found")]
    NoExpectationEntryFound,

    #[error("Multiple expected entries found with transaction ids: {transaction_ids:?}")]
    MultipleExpectedEntriesFound { transaction_ids: Vec<String> },

    #[error("Duplicate entry detected")]
    DuplicateEntry,

    #[error("Missing unique field for duplicate detection: {0}")]
    MissingUniqueField(EntryField),

    #[error("Missing grouping field: {0}")]
    MissingGroupingField(EntryField),

    #[error("Internal error: {0}")]
    InternalError(String),
}

#[derive(Debug, Clone)]
pub enum MatchRuleValidation<T> {
    Passed,
    Failed(T),
}

#[derive(Debug, Clone)]
pub enum AmountMismatch {
    Failed(AmountMismatchDetail),
    WithinTolerance(ToleranceDetail),
}

#[derive(Debug, Clone)]
pub struct AmountMismatchDetail {
    pub expected: MinorUnit,
    pub actual: MinorUnit,
    pub currency: Currency,
}

#[derive(Debug, Clone)]
pub struct ToleranceDetail {
    pub tolerance_amount: MinorUnit,
    pub currency: Currency,
    pub tolerance_balance_direction: BalanceDirection,
    pub tolerance_account_id: String,
}

#[derive(Debug, Clone)]
pub struct BalanceDirectionMismatch {
    pub expected: BalanceDirection,
    pub actual: BalanceDirection,
}

#[derive(Debug, Clone)]
pub struct CurrencyMismatch {
    pub expected: Currency,
    pub actual: Currency,
}

#[derive(Debug, Clone)]
pub struct MetadataMismatch {
    pub mismatched_fields: Vec<FieldMismatchDetail>,
}

pub type ProcessingResult<T> = Result<T, Report<ProcessingError>>;

pub async fn process_staging_entry_core_v2(
    state: &AppState,
    staging_entry: DieselStagingEntry,
    check_duplicate_exists: bool,
) -> ReconEngineResult<ReconTriggerResponse> {
    use recon_env::probe::timed;
    let mode = format!("{:?}", staging_entry.processing_mode);
    let merchant_encryptor = state
        .encryption_client
        .get_encryptor_for_merchant(staging_entry.merchant_id.clone());

    let domain_staging_entry: DomainStagingEntry = process_or_fail!(
        async {
            timed("recon 1 decrypt staging entry", staging_entry
                .clone()
                .convert_back(&merchant_encryptor))
                .await
                .change_context(ProcessingError::InternalError(
                    "Failed to decrypt staging_entry".to_string(),
                ))
        },
        state,
        &staging_entry
    );

    let transformation_config = timed("recon 2 find transformation config", state
        .store
        .find_transformation_config_by_id_and_profile_id(
            &domain_staging_entry.transformation_id,
            &domain_staging_entry.profile_id,
        ))
        .await
        .to_not_found_response(|| ReconEngineError::InternalServerError)?;

    let metadata_schema = timed("recon 3 find metadata schema", state
        .store
        .find_metadata_schema_by_id_and_profile_id(
            &transformation_config.metadata_schema_id,
            &transformation_config.profile_id,
        ))
        .await
        .to_not_found_response(|| ReconEngineError::InternalServerError)?;

    if check_duplicate_exists {
        process_or_fail!(
            timed("recon 4 duplicate check", check_for_duplicate(state, &domain_staging_entry, &metadata_schema)),
            state,
            &staging_entry
        );
    }

    let processing_decision = process_or_fail!(
        timed(format!("recon 5 rule orchestration {mode}"), rule_orchestration::rule_orchestration_v2(state, &domain_staging_entry, metadata_schema)),
        state,
        &staging_entry
    );

    let ProcessingDecisionOutput {
        transaction,
        aging_config,
    } = match processing_decision {
        ProcessingDecision::ProcessAsTransaction {
            context,
            recon_rule,
        } => {
            let label = format!("{} [{}] {mode}", recon_rule.name, strategy_name(&recon_rule.strategy));
            recon_env::probe::note(label.clone());
            let strategy = recon_rule.strategy;
            let prep_data = process_or_fail!(
                timed(format!("recon 6 prep | {label}"), strategy.get_recon_engine_type().prep_transaction(
                    state,
                    domain_staging_entry.clone(),
                    *context
                )),
                state,
                &staging_entry
            );

            let transaction_context = process_or_fail!(
                timed(format!("recon 7 create context | {label}"), prep_data.create_transaction_context(state)),
                state,
                &staging_entry
            );

            ProcessingDecisionOutput {
                transaction: process_or_fail!(
                    timed(format!("recon 8 write | {label}"), transaction_context.process_transaction_context(state)),
                    state,
                    &staging_entry
                ),
                aging_config: recon_rule.aging_config,
            }
        }
        ProcessingDecision::ProcessAsConfirmation {
            context,
            recon_rule,
        } => {
            let label = format!("{} [{}] {mode}", recon_rule.name, strategy_name(&recon_rule.strategy));
            recon_env::probe::note(label.clone());
            let strategy = recon_rule.strategy;
            let prep_confirmation = process_or_fail!(
                timed(format!("recon 6 prep | {label}"), strategy.get_recon_engine_type().prep_confirmation(
                    state,
                    domain_staging_entry.clone(),
                    *context
                )),
                state,
                &staging_entry
            );

            let confirmation_context = process_or_fail!(
                timed(format!("recon 7 create context | {label}"), prep_confirmation.create_confirmation_context(state)),
                state,
                &staging_entry
            );

            ProcessingDecisionOutput {
                transaction: process_or_fail!(
                    timed(format!("recon 8 write | {label}"), confirmation_context.process_confirmation_context(state)),
                    state,
                    &staging_entry
                ),
                aging_config: recon_rule.aging_config,
            }
        }
    };

    let _response_timer = recon_env::probe::timer("recon 9 build response");
    let domain_transaction: DomainTransaction = transaction
        .convert_back(&merchant_encryptor)
        .await
        .change_context(ReconEngineError::InternalServerError)?;

    let modified_by = domain_transaction
        .get_modified_by(state, staging_entry.merchant_id, staging_entry.profile_id)
        .await
        .change_context(ReconEngineError::InternalServerError)?;

    let recon_transaction = domain_transaction
        .to_response(&aging_config, modified_by)
        .change_context(ReconEngineError::InternalServerError)?;

    Ok(ReconTriggerResponse::Success(Box::new(recon_transaction)))
}

fn strategy_name(strategy: &common_types::recon_rule::ReconStrategy) -> String {
    let debug = format!("{strategy:?}");
    ["SingleSingle", "SingleMany", "ManySingle", "ManyMany"]
        .into_iter()
        .find(|name| debug.contains(name))
        .map(|name| {
            if debug.contains("OneToMany(") {
                format!("one_to_many {name}")
            } else {
                name.to_string()
            }
        })
        .unwrap_or_else(|| "unknown".to_string())
}

pub async fn process_error_context(
    state: &AppState,
    error: Report<ProcessingError>,
    staging_entry: &DieselStagingEntry,
) -> ReconEngineResult<String> {
    let _timer = recon_env::probe::timer(format!("recon 0 manual review write ({})", format!("{:?}", error.current_context()).split(|c| c == '(' || c == ' ' || c == '{').next().unwrap_or("")));
    logging::error!(
        "Processing failed for staging entry {}: {:?}",
        &staging_entry.id,
        error
    );

    let manual_review_data = StagingEntryData::V2(StagingEntryDataV2::NeedsManualReview(
        ManualReviewData::V1(ManualReviewDataV1 {
            error_type: error.current_context().clone().into(),
        }),
    ));

    let conn = state
        .store
        .write_conn()
        .await
        .change_context(ReconEngineError::InternalServerError)?;

    conn.transaction(|conn| async move {
        // Step 1: Archive the existing staging entry
        let archive_update = StagingEntryUpdate::DiscardUpdate {
            original_data: staging_entry.data.clone(),
        };

        DieselStagingEntry::update_by_id(&conn, &staging_entry.id, archive_update.into())
            .await
            .map_err(|e| {
                logging::error!("Failed to archive staging entry: {:?}", e);
                *e.current_context()
            })?;

        // Step 2: Create new staging entry with manual review status
        let manual_review_staging_entry_new = StagingEntryNew::new_versioned(
            staging_entry.clone(),
            StagingEntryVersionUpdate::NeedsManualReview {
                data: manual_review_data,
            },
            None,
        );

        // Insert the manual review staging entry
        manual_review_staging_entry_new
            .insert(&conn)
            .await
            .map_err(|e| {
                logging::error!("Failed to insert manual review staging entry: {:?}", e);
                *e.current_context()
            })?;

        Result::<_, DatabaseError>::Ok(())
    })
    .await
    .change_context(ReconEngineError::InternalServerError)?;

    Ok(error.to_string())
}
