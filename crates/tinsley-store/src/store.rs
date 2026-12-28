//! Pool setup, embedded migrations, health and schema-version checks.

use std::str::FromStr;
use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgConnection, PgPoolOptions};
use sqlx::{Connection, PgPool, Postgres, Transaction};

use crate::error::StoreError;

/// Default application_name reported to PostgreSQL (`pg_stat_activity`).
pub const DEFAULT_APPLICATION_NAME: &str = "tinsley-store";
pub const DEFAULT_ACQUIRE_TIMEOUT: Duration = Duration::from_secs(2);
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(300);
pub const DEFAULT_MAX_LIFETIME: Duration = Duration::from_secs(1800);
pub const DEFAULT_STATEMENT_TIMEOUT_MS: u64 = 5_000;
pub const DEFAULT_LOCK_TIMEOUT_MS: u64 = 1_000;
pub const DEFAULT_IDLE_IN_TRANSACTION_TIMEOUT_MS: u64 = 10_000;

/// Pool and per-connection timeout configuration.
#[derive(Debug, Clone)]
pub struct StoreConfig {
    pub max_connections: u32,
    pub acquire_timeout: Duration,
    pub idle_timeout: Option<Duration>,
    pub max_lifetime: Option<Duration>,
    pub statement_timeout_ms: u64,
    pub lock_timeout_ms: u64,
    pub idle_in_transaction_timeout_ms: u64,
    pub application_name: String,
}

impl Default for StoreConfig {
    fn default() -> Self {
        StoreConfig {
            max_connections: 8,
            acquire_timeout: DEFAULT_ACQUIRE_TIMEOUT,
            idle_timeout: Some(DEFAULT_IDLE_TIMEOUT),
            max_lifetime: Some(DEFAULT_MAX_LIFETIME),
            statement_timeout_ms: DEFAULT_STATEMENT_TIMEOUT_MS,
            lock_timeout_ms: DEFAULT_LOCK_TIMEOUT_MS,
            idle_in_transaction_timeout_ms: DEFAULT_IDLE_IN_TRANSACTION_TIMEOUT_MS,
            application_name: DEFAULT_APPLICATION_NAME.to_string(),
        }
    }
}

impl StoreConfig {
    pub fn with_max_connections(mut self, max_connections: u32) -> Self {
        self.max_connections = max_connections.max(1);
        self
    }
}

/// Health snapshot. `schema_version` is the applied max migration version read
/// through `ops.schema_version()`; `expected_schema_version` is the max version
/// embedded in this binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthReport {
    pub ok: bool,
    pub server_version: String,
    pub schema_version: i64,
    pub expected_schema_version: i64,
    pub schema_ok: bool,
}

/// Embedded migrations (`crates/tinsley-store/migrations`).
pub fn migrator() -> sqlx::migrate::Migrator {
    sqlx::migrate!("./migrations")
}

/// Highest migration version compiled into this binary.
pub fn expected_schema_version() -> i64 {
    migrator()
        .migrations
        .iter()
        .map(|m| m.version)
        .max()
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationReport {
    pub from_version: i64,
    pub to_version: i64,
    pub expected_version: i64,
    pub applied_versions: Vec<i64>,
    /// True when the database already had every embedded migration applied.
    pub already_current: bool,
}

fn connect_options(
    database_url: &str,
    config: &StoreConfig,
) -> Result<PgConnectOptions, StoreError> {
    let opts = PgConnectOptions::from_str(database_url)
        .map_err(|e| StoreError::Config(format!("invalid database url: {e}")))?;
    Ok(opts.application_name(&config.application_name).options([
        ("statement_timeout", config.statement_timeout_ms.to_string()),
        ("lock_timeout", config.lock_timeout_ms.to_string()),
        (
            "idle_in_transaction_session_timeout",
            config.idle_in_transaction_timeout_ms.to_string(),
        ),
    ]))
}

/// Apply embedded migrations using `database_url` (intended for the migration
/// role; runtime roles must not run DDL). Safe to run repeatedly: a second run
/// with no new migrations is a no-op.
pub async fn run_migrations(database_url: &str) -> Result<MigrationReport, StoreError> {
    let mut config = StoreConfig::default();
    config.max_connections = 1;
    config.application_name = "tinsley-migrator".to_string();
    let opts = connect_options(database_url, &config)?;
    let mut conn = PgConnection::connect_with(&opts)
        .await
        .map_err(StoreError::from_sqlx)?;

    let ledger_exists: bool =
        sqlx::query_scalar("SELECT to_regclass('public._sqlx_migrations') IS NOT NULL")
            .fetch_one(&mut conn)
            .await
            .map_err(StoreError::from_sqlx)?;

    let before: Vec<i64> = if ledger_exists {
        sqlx::query_scalar(
            "SELECT version FROM public._sqlx_migrations WHERE success ORDER BY version",
        )
        .fetch_all(&mut conn)
        .await
        .map_err(StoreError::from_sqlx)?
    } else {
        Vec::new()
    };
    let from_version = before.last().copied().unwrap_or(0);

    let m = migrator();
    let expected_versions: Vec<i64> = {
        let mut v: Vec<i64> = m.migrations.iter().map(|x| x.version).collect();
        v.sort_unstable();
        v
    };
    let already_current = expected_versions.iter().all(|v| before.contains(v));

    m.run(&mut conn)
        .await
        .map_err(|e| StoreError::Database(sqlx::Error::Migrate(Box::new(e))))?;

    let after: Vec<i64> = sqlx::query_scalar(
        "SELECT version FROM public._sqlx_migrations WHERE success ORDER BY version",
    )
    .fetch_all(&mut conn)
    .await
    .map_err(StoreError::from_sqlx)?;
    let to_version = after.last().copied().unwrap_or(0);
    let applied_versions: Vec<i64> = after
        .iter()
        .copied()
        .filter(|v| !before.contains(v))
        .collect();

    Ok(MigrationReport {
        from_version,
        to_version,
        expected_version: expected_schema_version(),
        applied_versions,
        already_current,
    })
}

/// Handle to the Tinsley database. Cheap to clone (wraps a `PgPool`).
#[derive(Clone)]
pub struct Store {
    pool: PgPool,
    config: StoreConfig,
}

impl Store {
    /// Build a pool with the G2 settings: configurable max connections,
    /// acquire_timeout 2s, statement_timeout 5s, lock_timeout 1s,
    /// application_name `tinsley-store` (overridable in [`StoreConfig`]).
    pub async fn connect(database_url: &str, config: StoreConfig) -> Result<Store, StoreError> {
        let opts = connect_options(database_url, &config)?;
        let pool = PgPoolOptions::new()
            .max_connections(config.max_connections)
            .acquire_timeout(config.acquire_timeout)
            .idle_timeout(config.idle_timeout)
            .max_lifetime(config.max_lifetime)
            .test_before_acquire(true)
            .connect_with(opts)
            .await
            .map_err(StoreError::from_sqlx)?;
        Ok(Store { pool, config })
    }

    /// Wrap an existing pool with default configuration.
    pub fn from_pool(pool: PgPool) -> Store {
        Store {
            pool,
            config: StoreConfig::default(),
        }
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub fn config(&self) -> &StoreConfig {
        &self.config
    }

    /// Begin an explicit transaction. Dropping the transaction without
    /// committing rolls it back.
    pub async fn begin(&self) -> Result<Transaction<'_, Postgres>, StoreError> {
        self.pool.begin().await.map_err(StoreError::from_sqlx)
    }

    /// Applied schema version (max successful migration version).
    pub async fn schema_version(&self) -> Result<i64, StoreError> {
        let version: i64 = sqlx::query_scalar("SELECT ops.schema_version()")
            .fetch_one(&self.pool)
            .await
            .map_err(StoreError::from_sqlx)?;
        Ok(version)
    }

    /// Fail closed when the database schema version differs from the version
    /// this binary was built against.
    pub async fn check_schema_version(&self) -> Result<(), StoreError> {
        let applied = self.schema_version().await?;
        let expected = expected_schema_version();
        if applied != expected {
            return Err(StoreError::Config(format!(
                "schema version mismatch: database {applied}, binary expects {expected}"
            )));
        }
        Ok(())
    }

    /// Health check: connectivity, server version, schema version match.
    pub async fn health(&self) -> Result<HealthReport, StoreError> {
        let one: i32 = sqlx::query_scalar("SELECT 1")
            .fetch_one(&self.pool)
            .await
            .map_err(StoreError::from_sqlx)?;
        let server_version: String = sqlx::query_scalar("SELECT current_setting('server_version')")
            .fetch_one(&self.pool)
            .await
            .map_err(StoreError::from_sqlx)?;
        let schema_version = self.schema_version().await?;
        let expected_schema_version = expected_schema_version();
        Ok(HealthReport {
            ok: one == 1 && schema_version == expected_schema_version,
            server_version,
            schema_version,
            expected_schema_version,
            schema_ok: schema_version == expected_schema_version,
        })
    }

    /// True when `error` is a serialization/deadlock failure that may be retried.
    pub fn is_retryable(error: &StoreError) -> bool {
        matches!(error, StoreError::Conflict(m) if m.contains("retry"))
    }
}
