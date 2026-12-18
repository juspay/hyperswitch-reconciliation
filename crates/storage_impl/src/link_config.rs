use async_trait::async_trait;
use common_enums::EntryLinkSide;
use diesel_models::{
    link_config::{LinkConfig, LinkConfigListFilter, LinkConfigNew, LinkConfigUpdate},
    StorageResult,
};

use crate::Store;

#[async_trait]
pub trait LinkConfigReadInterface {
    async fn list_link_configs_by_profile_id(
        &self,
        profile_id: &str,
        filter: LinkConfigListFilter,
    ) -> StorageResult<Vec<LinkConfig>>;

    async fn find_link_config_by_profile_id_and_link_config_id(
        &self,
        profile_id: &str,
        link_config_id: &str,
    ) -> StorageResult<LinkConfig>;

    async fn list_active_link_configs_by_acc_rule_profile(
        &self,
        account_id: &str,
        rule_id: &str,
        profile_id: &str,
        link_side: &EntryLinkSide,
    ) -> StorageResult<Vec<LinkConfig>>;
}

#[async_trait]
pub trait LinkConfigWriteInterface {
    async fn insert_link_config(&self, link_config: LinkConfigNew) -> StorageResult<LinkConfig>;

    async fn update_link_config_by_profile_id_and_link_config_id(
        &self,
        profile_id: &str,
        link_config_id: &str,
        update: LinkConfigUpdate,
    ) -> StorageResult<LinkConfig>;
}

#[async_trait]
impl LinkConfigReadInterface for Store {
    async fn list_link_configs_by_profile_id(
        &self,
        profile_id: &str,
        filter: LinkConfigListFilter,
    ) -> StorageResult<Vec<LinkConfig>> {
        let conn = self.read_conn().await?;
        LinkConfig::list_by_profile_id(&conn, profile_id, filter).await
    }

    async fn find_link_config_by_profile_id_and_link_config_id(
        &self,
        profile_id: &str,
        link_config_id: &str,
    ) -> StorageResult<LinkConfig> {
        let conn = self.read_conn().await?;
        LinkConfig::find_by_profile_id_and_link_config_id(&conn, profile_id, link_config_id).await
    }

    async fn list_active_link_configs_by_acc_rule_profile(
        &self,
        account_id: &str,
        rule_id: &str,
        profile_id: &str,
        link_side: &EntryLinkSide,
    ) -> StorageResult<Vec<LinkConfig>> {
        crate::config_cache::ACTIVE_LINK_CONFIGS
            .get_or_load(
                format!("{account_id}|{rule_id}|{profile_id}|{link_side:?}"),
                async {
                    let conn = self.read_conn().await?;
                    LinkConfig::list_active_by_acc_rule_profile(
                        &conn, account_id, rule_id, profile_id, link_side,
                    )
                    .await
                },
            )
            .await
    }
}

#[async_trait]
impl LinkConfigWriteInterface for Store {
    async fn update_link_config_by_profile_id_and_link_config_id(
        &self,
        profile_id: &str,
        link_config_id: &str,
        update: LinkConfigUpdate,
    ) -> StorageResult<LinkConfig> {
        crate::config_cache::ACTIVE_LINK_CONFIGS.clear();
        let conn = self.write_conn().await?;
        LinkConfig::update_by_profile_id_and_link_config_id(
            &conn,
            profile_id,
            link_config_id,
            update.into(),
        )
        .await
    }

    async fn insert_link_config(&self, link_config: LinkConfigNew) -> StorageResult<LinkConfig> {
        crate::config_cache::ACTIVE_LINK_CONFIGS.clear();
        let conn = self.write_conn().await?;
        link_config.insert(&conn).await
    }
}
