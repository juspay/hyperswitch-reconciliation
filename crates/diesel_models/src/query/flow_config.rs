use async_bb8_diesel::AsyncRunQueryDsl;
use diesel::{debug_query, pg::Pg, prelude::*};
use error_stack::ResultExt;
use recon_env::logging;

use crate::{
    connection::{ReadConnection, WriteConnection},
    errors::DatabaseError,
    flow_config::{FlowConfig, FlowConfigNew},
    query::generics,
    schema::flow_config::{self, dsl},
    StorageResult,
};

impl FlowConfig {
    pub async fn list_active_by_profile_id(
        conn: &impl ReadConnection,
        profile_id: &str,
    ) -> StorageResult<Vec<Self>> {
        let query = dsl::flow_config
            .filter(dsl::profile_id.eq(profile_id.to_owned()))
            .filter(dsl::is_active.eq(true))
            .order((dsl::created_at.asc(), dsl::id.asc()));

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<flow_config::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(DatabaseError::Others)
        .attach_with(|| {
            format!("Error while listing active flow configs for profile_id: {profile_id}")
        })
    }
}

impl FlowConfigNew {
    pub async fn insert(self, conn: &impl WriteConnection) -> StorageResult<FlowConfig> {
        generics::generic_insert(conn, self).await
    }
}
