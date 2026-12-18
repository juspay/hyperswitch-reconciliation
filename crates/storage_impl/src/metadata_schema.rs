use async_trait::async_trait;
use common_types::metadata_schema::ListMetadataSchemasFilters;
use diesel_models::{
    metadata_schema::{
        MetadataSchema, MetadataSchemaNew, MetadataSchemaUpdate, MetadataSchemaVersionUpdate,
    },
    StorageResult,
};

use crate::Store;

#[async_trait]
pub trait MetadataSchemaReadInterface {
    async fn find_metadata_schema_by_id_and_profile_id(
        &self,
        id: &str,
        profile_id: &str,
    ) -> StorageResult<MetadataSchema>;

    async fn list_metadata_schemas_by_ids_and_profile_id(
        &self,
        ids: Vec<String>,
        profile_id: &str,
    ) -> StorageResult<Vec<MetadataSchema>>;

    async fn list_metadata_schemas_by_profile_id(
        &self,
        profile_id: &str,
        filters: ListMetadataSchemasFilters,
    ) -> StorageResult<Vec<MetadataSchema>>;
}

#[async_trait]
pub trait MetadataSchemaWriteInterface {
    async fn insert_metadata_schema(
        &self,
        metadata_schema: MetadataSchemaNew,
    ) -> StorageResult<MetadataSchema>;

    /// Create a new metadata schema version with incremented version number
    async fn create_new_metadata_schema_version(
        &self,
        previous_version: MetadataSchema,
        version_update: MetadataSchemaVersionUpdate,
    ) -> StorageResult<MetadataSchema>;

    async fn update_metadata_schema_by_id(
        &self,
        id: &str,
        update: MetadataSchemaUpdate,
    ) -> StorageResult<MetadataSchema>;
}

#[async_trait]
impl MetadataSchemaReadInterface for Store {
    async fn find_metadata_schema_by_id_and_profile_id(
        &self,
        id: &str,
        profile_id: &str,
    ) -> StorageResult<MetadataSchema> {
        crate::config_cache::METADATA_SCHEMAS
            .get_or_load(format!("{id}|{profile_id}"), async {
                let conn = self.read_conn().await?;
                MetadataSchema::find_by_id_and_profile_id(&conn, id, profile_id).await
            })
            .await
    }

    async fn list_metadata_schemas_by_ids_and_profile_id(
        &self,
        ids: Vec<String>,
        profile_id: &str,
    ) -> StorageResult<Vec<MetadataSchema>> {
        crate::config_cache::METADATA_SCHEMA_LISTS
            .get_or_load(format!("{ids:?}|{profile_id}"), async {
            let conn = self.read_conn().await?;
            MetadataSchema::list_by_ids_and_profile_id(&conn, ids, profile_id).await
            })
            .await
    }

    async fn list_metadata_schemas_by_profile_id(
        &self,
        profile_id: &str,
        filters: ListMetadataSchemasFilters,
    ) -> StorageResult<Vec<MetadataSchema>> {
        let conn = self.read_conn().await?;
        MetadataSchema::list_by_profile_id(&conn, profile_id, filters).await
    }
}

#[async_trait]
impl MetadataSchemaWriteInterface for Store {
    async fn insert_metadata_schema(
        &self,
        metadata_schema: MetadataSchemaNew,
    ) -> StorageResult<MetadataSchema> {
        crate::config_cache::clear_all();
        crate::config_cache::clear_all();
        crate::config_cache::clear_all();
        let conn = self.write_conn().await?;
        metadata_schema.insert(&conn).await
    }

    async fn create_new_metadata_schema_version(
        &self,
        previous_version: MetadataSchema,
        version_update: MetadataSchemaVersionUpdate,
    ) -> StorageResult<MetadataSchema> {
        let conn = self.write_conn().await?;
        let new_version = MetadataSchemaNew::new_versioned(previous_version, version_update);
        new_version.insert(&conn).await
    }

    async fn update_metadata_schema_by_id(
        &self,
        id: &str,
        update: MetadataSchemaUpdate,
    ) -> StorageResult<MetadataSchema> {
        let conn = self.write_conn().await?;
        MetadataSchema::update_by_id(&conn, id, update.into()).await
    }
}
