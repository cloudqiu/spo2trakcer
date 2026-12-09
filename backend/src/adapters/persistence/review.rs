//! The repository of the checkpoints and the decisions of the operator.
//!
//! The tables hold facts: a checkpoint, the readings that are its candidates, and the
//! decisions the operator made. The outcome of a checkpoint follows from them by the
//! domain rules, so the database never stores a second copy of it.
//!
//! A decision is only written while the checkpoint still has the version the reviewer
//! loaded. The version is the guard against a decision that lost a race with another
//! decision or with a new upload.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::{SqliteConnection, SqlitePool};

use crate::adapters::persistence::checkpoints::{self, failure, stamp};
use crate::application::ports::{
    BoxFuture, ReviewStore, StorageFailure, StoredCheckpoint, StoredDecision,
};

/// The SQLite backed repository of the checkpoints and the decisions.
#[derive(Clone)]
pub struct SqliteReviewStore {
    pool: SqlitePool,
}

impl SqliteReviewStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

impl ReviewStore for SqliteReviewStore {
    fn list_checkpoints(
        &self,
        from: NaiveDate,
        through: NaiveDate,
    ) -> BoxFuture<Result<Vec<StoredCheckpoint>, StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let mut connection = pool.acquire().await.map_err(failure)?;
            checkpoints::load_checkpoints(&mut connection, from, through).await
        })
    }

    fn load_checkpoint(
        &self,
        checkpoint_record_id: String,
    ) -> BoxFuture<Result<Option<StoredCheckpoint>, StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let mut connection = pool.acquire().await.map_err(failure)?;
            checkpoints::load_checkpoint(&mut connection, &checkpoint_record_id).await
        })
    }

    fn save_decision(
        &self,
        decision: StoredDecision,
        expected_version: u64,
    ) -> BoxFuture<Result<bool, StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let mut connection = pool.acquire().await.map_err(failure)?;

            // The write lock is taken before the version is read, so a decision that
            // runs at the same time waits for the other one instead of both writing.
            sqlx::query("BEGIN IMMEDIATE")
                .execute(&mut *connection)
                .await
                .map_err(failure)?;

            let result = write_decision(&mut connection, &decision, expected_version).await;
            match result {
                Ok(written) => {
                    if let Err(error) = sqlx::query("COMMIT").execute(&mut *connection).await {
                        let _ = sqlx::query("ROLLBACK").execute(&mut *connection).await;
                        return Err(failure(error));
                    }
                    Ok(written)
                }
                Err(failure) => {
                    let _ = sqlx::query("ROLLBACK").execute(&mut *connection).await;
                    Err(failure)
                }
            }
        })
    }
}

/// Writes a decision while the checkpoint still has the expected version.
///
/// It reports whether the decision was written. A checkpoint that moved in the meantime
/// refuses the write, so the reviewer has to load it again.
async fn write_decision(
    connection: &mut SqliteConnection,
    decision: &StoredDecision,
    expected_version: u64,
) -> Result<bool, StorageFailure> {
    let result = sqlx::query(
        "UPDATE checkpoints SET review_version = review_version + 1, updated_at = ? \
         WHERE id = ? AND review_version = ?",
    )
    .bind(stamp(Utc::now()))
    .bind(&decision.checkpoint_record_id)
    .bind(expected_version as i64)
    .execute(&mut *connection)
    .await
    .map_err(failure)?;

    if result.rows_affected() != 1 {
        return Ok(false);
    }

    let measurement = decision.measurement;
    let (spo2_percent, heart_rate_bpm, measured_at, entered_time_zone, entered_offset_minutes) =
        match measurement {
            Some(measurement) => (
                Some(measurement.spo2().percent()),
                Some(measurement.heart_rate().beats_per_minute() as i64),
                Some(stamp(measurement.measured_at())),
                Some(measurement.entered_zone().name().to_string()),
                Some(measurement.entered_offset_minutes()),
            ),
            None => (None, None, None, None, None),
        };

    sqlx::query(
        "INSERT INTO review_decisions (id, checkpoint_id, reviewer_id, reviewer_label, action, \
         candidate_reading_id, spo2_percent, heart_rate_bpm, measured_at, entered_time_zone, \
         entered_offset_minutes, reviewed_version, decided_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&decision.id)
    .bind(&decision.checkpoint_record_id)
    .bind(&decision.reviewer_id)
    .bind(&decision.reviewer_label)
    .bind(&decision.action)
    .bind(&decision.candidate_reading_id)
    .bind(spo2_percent)
    .bind(heart_rate_bpm)
    .bind(measured_at)
    .bind(entered_time_zone)
    .bind(entered_offset_minutes)
    .bind(decision.reviewed_version as i64)
    .bind(stamp(decision.decided_at))
    .execute(&mut *connection)
    .await
    .map_err(failure)?;

    Ok(true)
}

/// The moment a decision was made, in the precision the facts are stored in.
pub fn decided_at(value: DateTime<Utc>) -> String {
    stamp(value)
}
