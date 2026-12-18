use async_bb8_diesel::AsyncRunQueryDsl;
use diesel::PgConnection;
use diesel_models::{connection::ReadConnection, errors::DatabaseError, StorageResult};
use error_stack::{Report, ResultExt};

use crate::config::Database;

pub type PgPool = bb8::Pool<async_bb8_diesel::ConnectionManager<PgConnection>>;

#[derive(Clone)]
pub struct Store {
    master_pool: PgPool,
}

impl Store {
    pub async fn new(master: &Database) -> StorageResult<Self> {
        Ok(Self {
            master_pool: diesel_make_pg_pool(master)
                .await
                .attach("Failed to create master pool")?,
        })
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

struct SqlProbe {
    started: Option<(std::time::Instant, String)>,
}

/// Keeps formatting cheap: stops after the statement text, before the bind values.
struct CappedText(String);

impl std::fmt::Write for CappedText {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        if self.0.len() > 6000 {
            return Err(std::fmt::Error);
        }
        self.0.push_str(s);
        Ok(())
    }
}

fn statement_shape(query: &dyn std::fmt::Display) -> String {
    use std::fmt::Write;
    let mut text = CappedText(String::new());
    let _ = write!(text, "{query}");
    let sql = without_column_lists(text.0.split("-- binds").next().unwrap_or("").trim());
    let sql = sql.as_str();
    let mut shape = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '$' {
            while chars.peek().is_some_and(|d| d.is_ascii_digit()) {
                chars.next();
            }
            shape.push('?');
        } else {
            shape.push(c);
        }
    }
    shape.chars().take(260).collect()
}

/// `SELECT <columns> FROM t WHERE ...` becomes `SELECT * FROM t WHERE ...`, and a RETURNING list is
/// dropped, so statements on one table differ by their WHERE clause.
fn without_column_lists(sql: &str) -> String {
    let sql = sql.split(" RETURNING ").next().unwrap_or(sql);
    match (sql.strip_prefix("SELECT "), sql.find(" FROM ")) {
        (Some(_), Some(from)) => format!("SELECT *{}", &sql[from..]),
        _ => sql.to_string(),
    }
}

impl diesel::connection::Instrumentation for SqlProbe {
    fn on_connection_event(&mut self, event: diesel::connection::InstrumentationEvent<'_>) {
        use diesel::connection::InstrumentationEvent;
        match event {
            InstrumentationEvent::StartQuery { query, .. } => {
                let shape = statement_shape(&query);
                self.started = Some((std::time::Instant::now(), shape));
            }
            InstrumentationEvent::FinishQuery { .. } => {
                if let Some((started, shape)) = self.started.take() {
                    recon_env::probe::record(format!("sql {shape}"), started.elapsed());
                }
            }
            _ => {}
        }
    }
}

fn sql_probe() -> Option<Box<dyn diesel::connection::Instrumentation>> {
    Some(Box::new(SqlProbe { started: None }))
}

pub(crate) async fn diesel_make_pg_pool(database: &Database) -> StorageResult<PgPool> {
    if std::env::var("PERF_PROBE_FILE").is_ok() {
        let _ = diesel::connection::set_default_instrumentation(sql_probe);
    }
    let manager =
        async_bb8_diesel::ConnectionManager::<PgConnection>::new(database.get_database_url());
    bb8::Pool::builder()
        .test_on_check_out(false)
        .build(manager)
        .await
        .map_err(Report::new)
        .change_context(DatabaseError::DatabaseConnectionError)
        .attach("Failed to create database connection pool")
}
