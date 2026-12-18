use async_trait::async_trait;
use common_enums::ReconRuleAccountType;
use diesel_models::{
    recon_rule_account::{ReconRuleAccount, ReconRuleAccountNew},
    StorageResult,
};

use crate::Store;

#[async_trait]
pub trait ReconRuleAccountReadInterface {
    async fn list_recon_rule_accounts_by_account_id_and_type(
        &self,
        account_id: &str,
        account_type: ReconRuleAccountType,
    ) -> StorageResult<Vec<ReconRuleAccount>>;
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
    async fn list_recon_rule_accounts_by_account_id_and_type(
        &self,
        account_id: &str,
        account_type: ReconRuleAccountType,
    ) -> StorageResult<Vec<ReconRuleAccount>> {
        crate::config_cache::RECON_RULE_ACCOUNT_LISTS
            .get_or_load(format!("{account_id}|{account_type:?}"), async {
            let conn = self.read_conn().await?;
            ReconRuleAccount::list_by_account_id_and_account_type(&conn, account_id, account_type).await
            })
            .await
    }
}

#[async_trait]
impl ReconRuleAccountWriteInterface for Store {
    async fn insert_recon_rule_account(
        &self,
        recon_rule_account: ReconRuleAccountNew,
    ) -> StorageResult<ReconRuleAccount> {
        crate::config_cache::clear_all();
        let conn = self.write_conn().await?;
        recon_rule_account.insert(&conn).await
    }
}
