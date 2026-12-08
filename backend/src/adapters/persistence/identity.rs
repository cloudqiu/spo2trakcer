//! The store for the server identity and its certificates.

use chrono::{DateTime, Utc};
use sqlx::{Row, SqlitePool};

use crate::application::ports::{
    BoxFuture, IdentityStore, StorageFailure, StoredCertificate, StoredIdentity,
};

/// The SQLite backed identity store.
#[derive(Clone)]
pub struct SqliteIdentityStore {
    pool: SqlitePool,
}

impl SqliteIdentityStore {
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

impl IdentityStore for SqliteIdentityStore {
    fn load_identity(&self) -> BoxFuture<Result<Option<StoredIdentity>, StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT instance_id, private_key_pem, created_at FROM server_identity LIMIT 1",
            )
            .fetch_optional(&pool)
            .await
            .map_err(failure)?;

            match row {
                Some(row) => Ok(Some(StoredIdentity {
                    instance_id: row.get("instance_id"),
                    private_key_pem: row.get("private_key_pem"),
                    created_at: moment(row.get("created_at"))?,
                })),
                None => Ok(None),
            }
        })
    }

    fn save_identity(&self, identity: StoredIdentity) -> BoxFuture<Result<(), StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO server_identity (instance_id, private_key_pem, created_at) \
                 VALUES (?, ?, ?) \
                 ON CONFLICT (instance_id) DO UPDATE SET private_key_pem = excluded.private_key_pem",
            )
            .bind(&identity.instance_id)
            .bind(&identity.private_key_pem)
            .bind(identity.created_at.to_rfc3339())
            .execute(&pool)
            .await
            .map_err(failure)?;
            Ok(())
        })
    }

    fn load_certificate(
        &self,
        subject_host: String,
    ) -> BoxFuture<Result<Option<StoredCertificate>, StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT subject_host, instance_id, certificate_pem, issued_at, expires_at \
                 FROM server_certificates WHERE subject_host = ?",
            )
            .bind(&subject_host)
            .fetch_optional(&pool)
            .await
            .map_err(failure)?;

            match row {
                Some(row) => Ok(Some(StoredCertificate {
                    subject_host: row.get("subject_host"),
                    instance_id: row.get("instance_id"),
                    certificate_pem: row.get("certificate_pem"),
                    issued_at: moment(row.get("issued_at"))?,
                    expires_at: moment(row.get("expires_at"))?,
                })),
                None => Ok(None),
            }
        })
    }

    fn save_certificate(
        &self,
        certificate: StoredCertificate,
    ) -> BoxFuture<Result<(), StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO server_certificates (subject_host, instance_id, certificate_pem, issued_at, expires_at) \
                 VALUES (?, ?, ?, ?, ?) \
                 ON CONFLICT (subject_host) DO UPDATE SET \
                 instance_id = excluded.instance_id, \
                 certificate_pem = excluded.certificate_pem, \
                 issued_at = excluded.issued_at, \
                 expires_at = excluded.expires_at",
            )
            .bind(&certificate.subject_host)
            .bind(&certificate.instance_id)
            .bind(&certificate.certificate_pem)
            .bind(certificate.issued_at.to_rfc3339())
            .bind(certificate.expires_at.to_rfc3339())
            .execute(&pool)
            .await
            .map_err(failure)?;
            Ok(())
        })
    }
}
