use async_trait::async_trait;
use diesel_models::{
    recon_rule_account::{ReconRuleAccount, ReconRuleAccountNew},
    StorageResult,
};

use crate::Store;

#[async_trait]
pub trait ReconRuleAccountReadInterface {
    async fn list_recon_rule_accounts_by_profile_ids(
        &self,
        profile_ids: Vec<String>,
    ) -> StorageResult<Vec<(String, ReconRuleAccount)>>;
}

#[async_trait]
pub trait ReconRuleAccountWriteInterface {
    async fn insert_recon_rule_account(
        &self,
        recon_rule_account: ReconRuleAccountNew,
    ) -> StorageResult<ReconRuleAccount>;
}

#[async_trait]
impl ReconRuleAccountReadInterface for Store {
    async fn list_recon_rule_accounts_by_profile_ids(
        &self,
        profile_ids: Vec<String>,
    ) -> StorageResult<Vec<(String, ReconRuleAccount)>> {
        let conn = self.read_conn().await?;
        ReconRuleAccount::list_by_profile_ids(&conn, profile_ids).await
    }
}

#[async_trait]
impl ReconRuleAccountWriteInterface for Store {
    async fn insert_recon_rule_account(
        &self,
        recon_rule_account: ReconRuleAccountNew,
    ) -> StorageResult<ReconRuleAccount> {
        let conn = self.write_conn().await?;
        recon_rule_account.insert(&conn).await
    }
}
