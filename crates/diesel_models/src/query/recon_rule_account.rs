use async_bb8_diesel::AsyncRunQueryDsl;
use common_enums::ReconRuleAccountType;
use diesel::{debug_query, pg::Pg, prelude::*};
use error_stack::ResultExt;
use recon_env::logging;

use crate::{
    connection::{ReadConnection, WriteConnection},
    errors,
    query::generics,
    recon_rule_account::{ReconRuleAccount, ReconRuleAccountNew},
    schema::{
        recon_rule,
        recon_rule_account::{self, dsl},
    },
    StorageResult,
};

impl ReconRuleAccountNew {
    pub async fn insert(self, conn: &impl WriteConnection) -> StorageResult<ReconRuleAccount> {
        generics::generic_insert(conn, self).await
    }
}

impl ReconRuleAccount {
    pub async fn list_by_account_id_and_account_type(
        conn: &impl ReadConnection,
        account_id: &str,
        account_type: ReconRuleAccountType,
    ) -> StorageResult<Vec<Self>> {
        let query = dsl::recon_rule_account
            .filter(dsl::account_id.eq(account_id.to_owned()))
            .filter(dsl::account_type.eq(account_type));

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<recon_rule_account::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(errors::DatabaseError::Others)
        .attach_with(|| {
            format!(
                "Error while listing recon rule accounts for account_id: {account_id} and account_type: {account_type}"
            )
        })
    }

    /// The account mappings of every rule of the given profiles, each with the profile
    /// ID of its rule, in a stable order.
    pub async fn list_by_profile_ids(
        conn: &impl ReadConnection,
        profile_ids: Vec<String>,
    ) -> StorageResult<Vec<(String, Self)>> {
        let profile_count = profile_ids.len();
        let query = dsl::recon_rule_account
            .inner_join(recon_rule::table.on(recon_rule::id.eq(dsl::rule_id)))
            .filter(recon_rule::profile_id.eq_any(profile_ids))
            .order((
                recon_rule::profile_id.asc(),
                dsl::rule_id.asc(),
                dsl::id.asc(),
            ))
            .select((recon_rule::profile_id, recon_rule_account::all_columns));

        logging::debug!(query = %debug_query::<Pg, _>(&query).to_string());

        generics::db_metrics::track_database_call::<recon_rule_account::table, _, _>(
            query.get_results_async(conn.inner()),
            generics::db_metrics::DatabaseOperation::Filter,
        )
        .await
        .change_context(errors::DatabaseError::Others)
        .attach_with(|| {
            format!("Error while listing recon rule accounts for {profile_count} profiles")
        })
    }
}
