use async_trait::async_trait;
use common_enums::ReconRuleAccountType;
use diesel_models::connection::WriteConnection;
use diesel_models::{
    errors::DatabaseError,
    recon_rule::{ReconRule, ReconRuleNew, ReconRuleUpdate},
    recon_rule_account::{ReconRuleAccount, ReconRuleAccountNew},
    StorageResult,
};
use error_stack::ResultExt;

use crate::Store;

#[async_trait]
pub trait ReconRuleReadInterface {
    async fn find_recon_rule_by_id(&self, rule_id: &str) -> StorageResult<ReconRule>;

    async fn find_recon_rule_by_profile_id_and_rule_id(
        &self,
        profile_id: &str,
        rule_id: &str,
    ) -> StorageResult<ReconRule>;

    async fn list_recon_rules_by_profile_id(
        &self,
        profile_id: &str,
        is_active: Option<bool>,
    ) -> StorageResult<Vec<ReconRule>>;

    async fn list_recon_rules_by_ids(
        &self,
        profile_id: &str,
        rule_ids: Vec<String>,
    ) -> StorageResult<Vec<ReconRule>>;

    /// Served from the configuration cache when Redis is available.
    async fn list_recon_rules_by_account_id_and_type(
        &self,
        profile_id: &str,
        account_id: &str,
        account_type: ReconRuleAccountType,
    ) -> StorageResult<Vec<ReconRule>>;
}

#[async_trait]
pub trait ReconRuleWriteInterface {
    async fn insert_recon_rule(&self, recon_rule: ReconRuleNew) -> StorageResult<ReconRule>;

    async fn create_recon_rule_with_sources_and_targets(
        &self,
        recon_rule: ReconRuleNew,
        accounts: Vec<ReconRuleAccountNew>,
    ) -> StorageResult<(ReconRule, Vec<ReconRuleAccount>)>;

    async fn update_recon_rule_by_id(
        &self,
        rule_id: &str,
        recon_rule_update: ReconRuleUpdate,
    ) -> StorageResult<ReconRule>;
}

#[async_trait]
impl ReconRuleReadInterface for Store {
    async fn find_recon_rule_by_id(&self, rule_id: &str) -> StorageResult<ReconRule> {
        let conn = self.read_conn().await?;
        ReconRule::find_by_rule_id(&conn, rule_id).await
    }

    async fn find_recon_rule_by_profile_id_and_rule_id(
        &self,
        profile_id: &str,
        rule_id: &str,
    ) -> StorageResult<ReconRule> {
        let conn = self.read_conn().await?;
        ReconRule::find_by_profile_id_and_rule_id(&conn, profile_id, rule_id).await
    }

    async fn list_recon_rules_by_profile_id(
        &self,
        profile_id: &str,
        is_active: Option<bool>,
    ) -> StorageResult<Vec<ReconRule>> {
        let conn = self.read_conn().await?;
        ReconRule::list_by_profile_id(&conn, profile_id, is_active).await
    }

    async fn list_recon_rules_by_ids(
        &self,
        profile_id: &str,
        rule_ids: Vec<String>,
    ) -> StorageResult<Vec<ReconRule>> {
        let conn = self.read_conn().await?;
        ReconRule::list_by_rule_ids(&conn, profile_id, rule_ids).await
    }

    async fn list_recon_rules_by_account_id_and_type(
        &self,
        profile_id: &str,
        account_id: &str,
        account_type: ReconRuleAccountType,
    ) -> StorageResult<Vec<ReconRule>> {
        let load = async {
            let conn = self.read_conn().await?;
            ReconRule::list_by_account_id_and_account_type(
                &conn,
                profile_id,
                account_id,
                account_type,
            )
            .await
        };

        self.get_or_load_config(
            profile_id,
            &format!("recon_rules:{account_type}:{account_id}"),
            load,
        )
        .await
    }
}

#[async_trait]
impl ReconRuleWriteInterface for Store {
    async fn insert_recon_rule(&self, recon_rule: ReconRuleNew) -> StorageResult<ReconRule> {
        let conn = self.write_conn().await?;
        let recon_rule = recon_rule.insert(&conn).await?;
        self.invalidate_configs(&recon_rule.profile_id).await;

        Ok(recon_rule)
    }

    async fn create_recon_rule_with_sources_and_targets(
        &self,
        recon_rule: ReconRuleNew,
        accounts: Vec<ReconRuleAccountNew>,
    ) -> StorageResult<(ReconRule, Vec<ReconRuleAccount>)> {
        let conn = self.write_conn().await?;

        let (created_rule, created_accounts) = conn
            .transaction(|connection_pool| async move {
                // Insert the main recon rule
                let created_rule = recon_rule
                    .insert(&connection_pool)
                    .await
                    .map_err(|_| DatabaseError::Others)?;

                // Insert all accounts
                let mut created_accounts = Vec::new();
                for account in accounts {
                    let created_account = account
                        .insert(&connection_pool)
                        .await
                        .map_err(|_| DatabaseError::Others)?;
                    created_accounts.push(created_account);
                }

                Ok::<_, DatabaseError>((created_rule, created_accounts))
            })
            .await
            .change_context(DatabaseError::Others)
            .attach("Failed to create recon rule with sources and targets in transaction")?;
        self.invalidate_configs(&created_rule.profile_id).await;

        Ok((created_rule, created_accounts))
    }

    async fn update_recon_rule_by_id(
        &self,
        rule_id: &str,
        recon_rule_update: ReconRuleUpdate,
    ) -> StorageResult<ReconRule> {
        let conn = self.write_conn().await?;
        let recon_rule =
            ReconRule::update_by_rule_id(&conn, rule_id, recon_rule_update.into()).await?;
        self.invalidate_configs(&recon_rule.profile_id).await;

        Ok(recon_rule)
    }
}
