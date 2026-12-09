//! Storage adapters.
//!
//! The store owns the SQLite database and applies the embedded migrations before the
//! service serves a request. The tables hold facts, and the outcome of a checkpoint is
//! derived from its current candidates and its decisions by the domain rules.

pub mod checkpoints;
pub mod devices;
pub mod identity;
pub mod ingestion;
pub mod review;
pub mod sessions;

use std::future::Future;
use std::path::Path;
use std::time::Duration;

use sqlx::migrate::MigrateError;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::SqlitePool;

use crate::application::ports::{Readiness, ReadinessProbe};

/// The service's database, with every embedded migration applied.
pub struct Store {
    pool: SqlitePool,
}

impl Store {
    /// Opens the database, creating the file when needed, and applies the embedded
    /// migrations. The service reports ready only after this succeeds.
    pub async fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(StoreError::Io)?;
            }
        }
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Self { pool })
    }

    /// Opens a database that lives only in memory, which keeps the tests fast.
    pub async fn open_in_memory() -> Result<Self, StoreError> {
        let options = SqliteConnectOptions::new()
            .in_memory(true)
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .min_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(options)
            .await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Self { pool })
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }
}

/// Reports readiness from the database, the service's first dependency.
#[derive(Clone)]
pub struct SqliteReadinessProbe {
    pool: SqlitePool,
}

impl SqliteReadinessProbe {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

impl ReadinessProbe for SqliteReadinessProbe {
    fn probe(&self) -> impl Future<Output = Readiness> + Send + 'static {
        let pool = self.pool.clone();
        async move {
            match sqlx::query_scalar::<_, i64>("SELECT 1")
                .fetch_one(&pool)
                .await
            {
                Ok(_) => Readiness::Ready,
                Err(error) => Readiness::NotReady {
                    reason: error.to_string(),
                },
            }
        }
    }
}

/// Why the store could not be opened.
#[derive(Debug)]
pub enum StoreError {
    Database(sqlx::Error),
    Migration(MigrateError),
    Io(std::io::Error),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Database(error) => write!(formatter, "the database failed: {error}"),
            StoreError::Migration(error) => write!(formatter, "the migrations failed: {error}"),
            StoreError::Io(error) => write!(formatter, "the database directory failed: {error}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<sqlx::Error> for StoreError {
    fn from(error: sqlx::Error) -> Self {
        StoreError::Database(error)
    }
}

impl From<MigrateError> for StoreError {
    fn from(error: MigrateError) -> Self {
        StoreError::Migration(error)
    }
}

impl From<std::io::Error> for StoreError {
    fn from(error: std::io::Error) -> Self {
        StoreError::Io(error)
    }
}
