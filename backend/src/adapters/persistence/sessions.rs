//! The store for the operator credential and its sessions.

use chrono::{DateTime, Utc};
use sqlx::{Row, SqlitePool};

use crate::application::ports::{
    BoxFuture, SessionStore, StorageFailure, StoredOperator, StoredSession,
};

/// The SQLite backed session store.
#[derive(Clone)]
pub struct SqliteSessionStore {
    pool: SqlitePool,
}

impl SqliteSessionStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

/// Reads a stored moment.
fn moment(value: String) -> Result<DateTime<Utc>, StorageFailure> {
    DateTime::parse_from_rfc3339(&value)
        .map(|stored| stored.with_timezone(&Utc))
        .map_err(|error| StorageFailure::new(format!("the stored time is not a moment: {error}")))
}

/// Turns a database failure into a storage failure.
fn failure(error: sqlx::Error) -> StorageFailure {
    StorageFailure::new(error.to_string())
}

impl SessionStore for SqliteSessionStore {
    fn load_operator(
        &self,
        username: String,
    ) -> BoxFuture<Result<Option<StoredOperator>, StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id, username, password_hash, updated_at FROM operators WHERE username = ?",
            )
            .bind(&username)
            .fetch_optional(&pool)
            .await
            .map_err(failure)?;

            match row {
                Some(row) => Ok(Some(StoredOperator {
                    id: row.get("id"),
                    username: row.get("username"),
                    password_hash: row.get("password_hash"),
                    updated_at: moment(row.get("updated_at"))?,
                })),
                None => Ok(None),
            }
        })
    }

    fn load_operator_by_id(
        &self,
        operator_id: String,
    ) -> BoxFuture<Result<Option<StoredOperator>, StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id, username, password_hash, updated_at FROM operators WHERE id = ?",
            )
            .bind(&operator_id)
            .fetch_optional(&pool)
            .await
            .map_err(failure)?;

            match row {
                Some(row) => Ok(Some(StoredOperator {
                    id: row.get("id"),
                    username: row.get("username"),
                    password_hash: row.get("password_hash"),
                    updated_at: moment(row.get("updated_at"))?,
                })),
                None => Ok(None),
            }
        })
    }

    fn save_operator(&self, operator: StoredOperator) -> BoxFuture<Result<(), StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO operators (id, username, password_hash, created_at, updated_at) \
                 VALUES (?, ?, ?, ?, ?) \
                 ON CONFLICT (id) DO UPDATE SET \
                 username = excluded.username, \
                 password_hash = excluded.password_hash, \
                 updated_at = excluded.updated_at",
            )
            .bind(&operator.id)
            .bind(&operator.username)
            .bind(&operator.password_hash)
            .bind(operator.updated_at.to_rfc3339())
            .bind(operator.updated_at.to_rfc3339())
            .execute(&pool)
            .await
            .map_err(failure)?;
            Ok(())
        })
    }

    fn load_session(
        &self,
        token_hash: String,
    ) -> BoxFuture<Result<Option<StoredSession>, StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id, operator_id, token_hash, csrf_token_hash, created_at, expires_at, revoked_at \
                 FROM admin_sessions WHERE token_hash = ?",
            )
            .bind(&token_hash)
            .fetch_optional(&pool)
            .await
            .map_err(failure)?;

            match row {
                Some(row) => {
                    let revoked_at = row
                        .get::<Option<String>, _>("revoked_at")
                        .map(moment)
                        .transpose()?;
                    Ok(Some(StoredSession {
                        id: row.get("id"),
                        operator_id: row.get("operator_id"),
                        token_hash: row.get("token_hash"),
                        csrf_token_hash: row.get("csrf_token_hash"),
                        created_at: moment(row.get("created_at"))?,
                        expires_at: moment(row.get("expires_at"))?,
                        revoked_at,
                    }))
                }
                None => Ok(None),
            }
        })
    }

    fn save_session(&self, session: StoredSession) -> BoxFuture<Result<(), StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO admin_sessions (id, operator_id, token_hash, csrf_token_hash, created_at, expires_at) \
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(&session.id)
            .bind(&session.operator_id)
            .bind(&session.token_hash)
            .bind(&session.csrf_token_hash)
            .bind(session.created_at.to_rfc3339())
            .bind(session.expires_at.to_rfc3339())
            .execute(&pool)
            .await
            .map_err(failure)?;
            Ok(())
        })
    }

    fn revoke_session(
        &self,
        session_id: String,
        revoked_at: DateTime<Utc>,
    ) -> BoxFuture<Result<(), StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            sqlx::query(
                "UPDATE admin_sessions SET revoked_at = ? WHERE id = ? AND revoked_at IS NULL",
            )
            .bind(revoked_at.to_rfc3339())
            .bind(&session_id)
            .execute(&pool)
            .await
            .map_err(failure)?;
            Ok(())
        })
    }

    fn revoke_all_sessions(
        &self,
        revoked_at: DateTime<Utc>,
    ) -> BoxFuture<Result<(), StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            sqlx::query("UPDATE admin_sessions SET revoked_at = ? WHERE revoked_at IS NULL")
                .bind(revoked_at.to_rfc3339())
                .execute(&pool)
                .await
                .map_err(failure)?;
            Ok(())
        })
    }
}
