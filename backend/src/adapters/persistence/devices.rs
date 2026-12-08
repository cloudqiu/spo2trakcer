//! The store for the pairing codes, the paired devices and the subject.

use chrono::{DateTime, Utc};
use sqlx::{Row, SqlitePool};

use crate::application::ports::{
    BoxFuture, DeviceStore, StorageFailure, StoredDevice, StoredPairingCode, StoredSubject,
};

/// The SQLite backed device store.
#[derive(Clone)]
pub struct SqliteDeviceStore {
    pool: SqlitePool,
}

impl SqliteDeviceStore {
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

impl DeviceStore for SqliteDeviceStore {
    fn save_pairing_code(&self, code: StoredPairingCode) -> BoxFuture<Result<(), StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO pairing_codes (id, code_hash, created_at, expires_at) \
                 VALUES (?, ?, ?, ?)",
            )
            .bind(&code.id)
            .bind(&code.code_hash)
            .bind(code.created_at.to_rfc3339())
            .bind(code.expires_at.to_rfc3339())
            .execute(&pool)
            .await
            .map_err(failure)?;
            Ok(())
        })
    }

    fn load_pairing_code(
        &self,
        code_hash: String,
    ) -> BoxFuture<Result<Option<StoredPairingCode>, StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id, code_hash, created_at, expires_at, claimed_at, claimed_device_id \
                 FROM pairing_codes WHERE code_hash = ?",
            )
            .bind(&code_hash)
            .fetch_optional(&pool)
            .await
            .map_err(failure)?;

            match row {
                Some(row) => {
                    let claimed_at = row
                        .get::<Option<String>, _>("claimed_at")
                        .map(moment)
                        .transpose()?;
                    Ok(Some(StoredPairingCode {
                        id: row.get("id"),
                        code_hash: row.get("code_hash"),
                        created_at: moment(row.get("created_at"))?,
                        expires_at: moment(row.get("expires_at"))?,
                        claimed_at,
                        claimed_device_id: row.get("claimed_device_id"),
                    }))
                }
                None => Ok(None),
            }
        })
    }

    fn claim_pairing_code(
        &self,
        code_id: String,
        claimed_at: DateTime<Utc>,
        device_id: String,
    ) -> BoxFuture<Result<bool, StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let result = sqlx::query(
                "UPDATE pairing_codes SET claimed_at = ?, claimed_device_id = ? \
                 WHERE id = ? AND claimed_at IS NULL",
            )
            .bind(claimed_at.to_rfc3339())
            .bind(&device_id)
            .bind(&code_id)
            .execute(&pool)
            .await
            .map_err(failure)?;
            Ok(result.rows_affected() == 1)
        })
    }

    fn save_device(&self, device: StoredDevice) -> BoxFuture<Result<(), StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO devices (id, subject_id, label, upload_token_hash, created_at) \
                 VALUES (?, ?, ?, ?, ?) \
                 ON CONFLICT (id) DO UPDATE SET \
                 label = excluded.label, \
                 upload_token_hash = excluded.upload_token_hash, \
                 revoked_at = NULL",
            )
            .bind(&device.id)
            .bind(&device.subject_id)
            .bind(&device.label)
            .bind(&device.upload_token_hash)
            .bind(device.created_at.to_rfc3339())
            .execute(&pool)
            .await
            .map_err(failure)?;
            Ok(())
        })
    }

    fn load_device(
        &self,
        device_id: String,
    ) -> BoxFuture<Result<Option<StoredDevice>, StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id, subject_id, label, upload_token_hash, created_at, revoked_at \
                 FROM devices WHERE id = ?",
            )
            .bind(&device_id)
            .fetch_optional(&pool)
            .await
            .map_err(failure)?;

            match row {
                Some(row) => {
                    let revoked_at = row
                        .get::<Option<String>, _>("revoked_at")
                        .map(moment)
                        .transpose()?;
                    Ok(Some(StoredDevice {
                        id: row.get("id"),
                        subject_id: row.get("subject_id"),
                        label: row.get("label"),
                        upload_token_hash: row.get("upload_token_hash"),
                        created_at: moment(row.get("created_at"))?,
                        revoked_at,
                    }))
                }
                None => Ok(None),
            }
        })
    }

    fn revoke_device(
        &self,
        device_id: String,
        revoked_at: DateTime<Utc>,
    ) -> BoxFuture<Result<bool, StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let result = sqlx::query(
                "UPDATE devices SET revoked_at = ? WHERE id = ? AND revoked_at IS NULL",
            )
            .bind(revoked_at.to_rfc3339())
            .bind(&device_id)
            .execute(&pool)
            .await
            .map_err(failure)?;
            Ok(result.rows_affected() == 1)
        })
    }

    fn load_subject(&self) -> BoxFuture<Result<Option<StoredSubject>, StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let row =
                sqlx::query("SELECT id, tracking_time_zone, created_at FROM subjects LIMIT 1")
                    .fetch_optional(&pool)
                    .await
                    .map_err(failure)?;

            match row {
                Some(row) => Ok(Some(StoredSubject {
                    id: row.get("id"),
                    tracking_time_zone: row.get("tracking_time_zone"),
                    created_at: moment(row.get("created_at"))?,
                })),
                None => Ok(None),
            }
        })
    }

    fn save_subject(&self, subject: StoredSubject) -> BoxFuture<Result<(), StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO subjects (id, tracking_time_zone, created_at) VALUES (?, ?, ?) \
                 ON CONFLICT (id) DO UPDATE SET tracking_time_zone = excluded.tracking_time_zone",
            )
            .bind(&subject.id)
            .bind(&subject.tracking_time_zone)
            .bind(subject.created_at.to_rfc3339())
            .execute(&pool)
            .await
            .map_err(failure)?;
            Ok(())
        })
    }
}
