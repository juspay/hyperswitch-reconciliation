use async_bb8_diesel::AsyncRunQueryDsl;
use diesel::PgConnection;
use diesel_models::{connection::ReadConnection, errors::DatabaseError, StorageResult};
use error_stack::{Report, ResultExt};

use crate::{config::Database, redis::RedisStore};

pub type PgPool = bb8::Pool<async_bb8_diesel::ConnectionManager<PgConnection>>;

#[derive(Clone)]
pub struct Store {
    master_pool: PgPool,
    redis_store: RedisStore,
}

impl Store {
    /// Creates a database-only store, for services such as reporting that do not use Redis.
    pub async fn new(master: &Database) -> StorageResult<Self> {
        Self::new_with_redis(master, RedisStore::default()).await
    }

    /// Combines the database pool with an already initialized Redis store.
    pub async fn new_with_redis(master: &Database, redis_store: RedisStore) -> StorageResult<Self> {
        Ok(Self {
            master_pool: diesel_make_pg_pool(master)
                .await
                .attach("Failed to create master pool")?,
            redis_store,
        })
    }

    pub(crate) fn redis_store(&self) -> &RedisStore {
        &self.redis_store
    }

    pub(crate) fn get_master_pool(&self) -> &PgPool {
        &self.master_pool
    }

    pub async fn health_check(&self) -> StorageResult<()> {
        let conn = self.read_conn().await?;
        diesel::select(diesel::dsl::sql::<diesel::sql_types::Integer>("1"))
            .get_result_async::<i32>(conn.inner())
            .await
            .map_err(Report::new)
            .change_context(DatabaseError::QueryFailed)
            .attach("Database health check query failed")?;
        Ok(())
    }
}

pub(crate) async fn diesel_make_pg_pool(database: &Database) -> StorageResult<PgPool> {
    let manager =
        async_bb8_diesel::ConnectionManager::<PgConnection>::new(database.get_database_url());
    bb8::Pool::builder()
        .build(manager)
        .await
        .map_err(Report::new)
        .change_context(DatabaseError::DatabaseConnectionError)
        .attach("Failed to create database connection pool")
}
