use async_bb8_diesel::AsyncRunQueryDsl;
use common_types::flow::ListFlowConfigsFilters;
use diesel::{debug_query, pg::Pg, prelude::*};
use error_stack::ResultExt;
use recon_env::logging;

use crate::{
    connection::{ReadConnection, WriteConnection},
    errors::DatabaseError,
    flow_config::{FlowConfig, FlowConfigNew, FlowConfigUpdateInternal},
    query::generics,
    schema::flow_config::{self, dsl},
    StorageResult,
};

impl FlowConfig {
    pub async fn list_by_profile_id(
        conn: &impl ReadConnection,
        profile_id: &str,
        filters: ListFlowConfigsFilters,
    ) -> StorageResult<Vec<Self>> {
        let mut query = dsl::flow_config
            .filter(dsl::profile_id.eq(profile_id.to_owned()))
            .order((dsl::created_at.asc(), dsl::id.asc()))
            .into_boxed();

        if let Some(is_active) = filters.is_active {
            query = query.filter(dsl::is_active.eq(is_active));
        }

        if let Some(rule_id) = filters.rule_id {
            query = query.filter(dsl::anchor_rule_id.eq(rule_id));
        }

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<flow_config::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| format!("Error while listing flow configs for profile_id: {profile_id}"))
    }

    pub async fn find_by_profile_id_and_flow_config_id(
        conn: &impl ReadConnection,
        profile_id: &str,
        flow_config_id: &str,
    ) -> StorageResult<Self> {
        let predicate = dsl::profile_id
            .eq(profile_id.to_owned())
            .and(dsl::id.eq(flow_config_id.to_owned()));

        generics::generic_find_one::<flow_config::table, _, _>(conn, predicate).await
    }

    pub async fn update_by_profile_id_and_flow_config_id(
        conn: &impl WriteConnection,
        profile_id: &str,
        flow_config_id: &str,
        update: FlowConfigUpdateInternal,
    ) -> StorageResult<Self> {
        let predicate = dsl::profile_id
            .eq(profile_id.to_owned())
            .and(dsl::id.eq(flow_config_id.to_owned()));

        generics::generic_update_with_unique_predicate_get_result::<flow_config::table, _, _, _>(
            conn, predicate, update,
        )
        .await
    }
}

impl FlowConfigNew {
    pub async fn insert(self, conn: &impl WriteConnection) -> StorageResult<FlowConfig> {
        generics::generic_insert(conn, self).await
    }
}
