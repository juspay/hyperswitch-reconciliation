use api_models::reporting::{
    ExceptionReportFilters, TransactionFlowReportFilters, TransactionReportFilters,
};
use common_utils::{auth::AuthContext, date_time};
use diesel_models::link_config::LinkConfigListFilter;
use error_stack::{Report, ResultExt};
use external_services::user::interfaces::UserInterface;
use std::collections::{HashMap, HashSet};
use storage_impl::{
    flow_config::FlowConfigReadInterface, link_config::LinkConfigReadInterface,
    recon_rule::ReconRuleReadInterface,
};

use crate::{
    config::ReportType,
    domain::reporting::{
        ExceptionReportLambdaPayload, TransactionFlowReportLambdaPayload,
        TransactionReportLambdaPayload,
    },
    errors::{
        conversions::StorageErrorExt,
        reporting::{ReportError, ReportResponse},
    },
    routes::AppState,
    types::ApplicationResponse,
    utils::flow_config::longest_rule_chain,
};

pub async fn generate_transaction_report(
    state: AppState,
    auth: AuthContext,
    filters: TransactionReportFilters,
) -> ReportResponse<()> {
    filters
        .validate()
        .map_err(|_| ReportError::TimeRangeValidationError)?;

    let rule = state
        .store
        .find_recon_rule_by_profile_id_and_rule_id(&auth.profile_id, &filters.rule_id)
        .await
        .to_not_found_response(|| ReportError::RuleNotFound {
            rule_id: filters.rule_id.clone(),
        })?;
    let missing_before = rule.aging_config.missing_before(date_time::now());

    let primary_email = state
        .user_client
        .get_user_by_id(
            auth.merchant_id.clone(),
            auth.profile_id.clone(),
            auth.user_id.clone().ok_or_else(|| {
                Report::new(ReportError::InternalServerError)
                    .attach("Report requested without a user")
            })?,
        )
        .await
        .change_context(ReportError::InternalServerError)?
        .email;
    let emails: HashSet<String> = filters
        .emails
        .into_iter()
        .chain(vec![primary_email])
        .collect();

    let payload = TransactionReportLambdaPayload {
        profile_id: auth.profile_id,
        rule_id: filters.rule_id,
        start_time: filters.time_range.start_time,
        end_time: filters.time_range.end_time.unwrap_or_else(date_time::now),
        emails: emails.into_iter().collect(),
        aging_less_than: missing_before,
    };
    let payload_bytes =
        serde_json::to_vec(&payload).change_context(ReportError::PayloadSerializationFailed)?;

    state
        .faas
        .invoke_event(
            state
                .config
                .reporting_service
                .function_name(ReportType::Transaction),
            payload_bytes,
        )
        .await
        .change_context(ReportError::LambdaInvocationFailed)?;

    Ok(ApplicationResponse::StatusOk)
}

pub async fn generate_exception_report(
    state: AppState,
    auth: AuthContext,
    filters: ExceptionReportFilters,
) -> ReportResponse<()> {
    filters
        .validate()
        .map_err(|_| ReportError::TimeRangeValidationError)?;

    let rule = state
        .store
        .find_recon_rule_by_profile_id_and_rule_id(&auth.profile_id, &filters.rule_id)
        .await
        .to_not_found_response(|| ReportError::RuleNotFound {
            rule_id: filters.rule_id.clone(),
        })?;
    let missing_before = rule.aging_config.missing_before(date_time::now());

    let primary_email = state
        .user_client
        .get_user_by_id(
            auth.merchant_id.clone(),
            auth.profile_id.clone(),
            auth.user_id.clone().ok_or_else(|| {
                Report::new(ReportError::InternalServerError)
                    .attach("Report requested without a user")
            })?,
        )
        .await
        .change_context(ReportError::InternalServerError)?
        .email;
    let emails: HashSet<String> = filters
        .emails
        .into_iter()
        .chain(vec![primary_email])
        .collect();

    let payload = ExceptionReportLambdaPayload {
        profile_id: auth.profile_id,
        rule_id: filters.rule_id,
        start_time: filters.time_range.start_time,
        end_time: filters.time_range.end_time.unwrap_or_else(date_time::now),
        emails: emails.into_iter().collect(),
        aging_less_than: missing_before,
    };
    let payload_bytes =
        serde_json::to_vec(&payload).change_context(ReportError::PayloadSerializationFailed)?;

    state
        .faas
        .invoke_event(
            state
                .config
                .reporting_service
                .function_name(ReportType::Exception),
            payload_bytes,
        )
        .await
        .change_context(ReportError::LambdaInvocationFailed)?;

    Ok(ApplicationResponse::StatusOk)
}

pub async fn generate_transaction_flow_report(
    state: AppState,
    auth: AuthContext,
    filters: TransactionFlowReportFilters,
) -> ReportResponse<()> {
    filters
        .validate()
        .map_err(|_| ReportError::TimeRangeValidationError)?;

    let flow_config = state
        .store
        .find_flow_config_by_profile_id_and_flow_config_id(
            &auth.profile_id,
            &filters.flow_config_id,
        )
        .await
        .to_not_found_response(|| ReportError::FlowConfigNotFound {
            flow_config_id: filters.flow_config_id.clone(),
        })?;
    if !flow_config.is_active {
        return Err(Report::new(ReportError::FlowConfigInactive {
            flow_config_id: flow_config.id,
        }));
    }

    let link_configs = state
        .store
        .list_link_configs_by_profile_id(&auth.profile_id, LinkConfigListFilter::default())
        .await
        .change_context(ReportError::InternalServerError)?;

    let transaction_rule_ids: HashMap<&str, &str> = link_configs
        .iter()
        .map(|link_config| {
            (
                link_config.id.as_str(),
                link_config.transaction_rule_id.as_str(),
            )
        })
        .collect();
    
    let max_legs = longest_rule_chain(
        &flow_config.anchor_rule_id,
        &flow_config.config_data,
        &transaction_rule_ids,
    )
    .change_context(ReportError::InternalServerError)?;

    let primary_email = state
        .user_client
        .get_user_by_id(
            auth.merchant_id.clone(),
            auth.profile_id.clone(),
            auth.user_id.clone().ok_or_else(|| {
                Report::new(ReportError::InternalServerError)
                    .attach("Report requested without a user")
            })?,
        )
        .await
        .change_context(ReportError::InternalServerError)?
        .email;
    let emails: HashSet<String> = filters
        .emails
        .into_iter()
        .chain(vec![primary_email])
        .collect();

    let payload = TransactionFlowReportLambdaPayload {
        profile_id: auth.profile_id,
        link_config_ids: flow_config.config_data.link_config_ids(),
        flow_config_id: flow_config.id,
        max_legs,
        start_time: filters.time_range.start_time,
        end_time: filters.time_range.end_time.unwrap_or_else(date_time::now),
        emails: emails.into_iter().collect(),
    };
    let payload_bytes =
        serde_json::to_vec(&payload).change_context(ReportError::PayloadSerializationFailed)?;

    state
        .faas
        .invoke_event(
            state
                .config
                .reporting_service
                .function_name(ReportType::TransactionFlow),
            payload_bytes,
        )
        .await
        .change_context(ReportError::LambdaInvocationFailed)?;

    Ok(ApplicationResponse::StatusOk)
}
