//! The repository of the checkpoints and the decisions of the operator.
//!
//! The tables hold facts: a checkpoint, the readings that are its candidates, and the
//! decisions the operator made. The outcome of a checkpoint follows from them by the
//! domain rules, so the database never stores a second copy of it.
//!
//! A decision is only written while the checkpoint still has the version the reviewer
//! loaded. The version is the guard against a decision that lost a race with another
//! decision or with a new upload.

use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use sqlx::{Row, SqliteConnection, SqlitePool};
use uuid::Uuid;

use spo2_tracker_domain::measurement::{HeartRate, Measurement, SpO2};

use crate::application::ports::{
    BoxFuture, ReviewStore, StorageFailure, StoredCandidate, StoredCheckpoint, StoredDecision,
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

/// Turns a database failure into a storage failure.
fn failure(error: sqlx::Error) -> StorageFailure {
    StorageFailure::new(error.to_string())
}

/// Reads a stored moment.
fn moment(value: String) -> Result<DateTime<Utc>, StorageFailure> {
    DateTime::parse_from_rfc3339(&value)
        .map(|stored| stored.with_timezone(&Utc))
        .map_err(|error| StorageFailure::new(format!("the stored time is not a moment: {error}")))
}

/// Reads a stored day.
fn day(value: String) -> Result<NaiveDate, StorageFailure> {
    NaiveDate::parse_from_str(&value, "%Y-%m-%d")
        .map_err(|error| StorageFailure::new(format!("the stored day is not a date: {error}")))
}

/// Rebuilds a measurement out of the values the database holds.
fn measurement_from(
    spo2_percent: f64,
    heart_rate_bpm: i64,
    measured_at: String,
    entered_time_zone: String,
    entered_offset_minutes: i32,
) -> Result<Measurement, StorageFailure> {
    let saturation =
        SpO2::new(spo2_percent).map_err(|error| StorageFailure::new(error.to_string()))?;
    let beats =
        u16::try_from(heart_rate_bpm).map_err(|error| StorageFailure::new(error.to_string()))?;
    let heart_rate =
        HeartRate::new(beats).map_err(|error| StorageFailure::new(error.to_string()))?;
    let zone = entered_time_zone
        .parse::<chrono_tz::Tz>()
        .map_err(|error| StorageFailure::new(format!("the stored zone is unknown: {error}")))?;
    Measurement::new(
        saturation,
        heart_rate,
        moment(measured_at)?,
        zone,
        entered_offset_minutes,
    )
    .map_err(|error| StorageFailure::new(error.to_string()))
}

/// The moment a fact was recorded, in the precision the facts are stored in.
fn stamp(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Millis, true)
}

impl ReviewStore for SqliteReviewStore {
    fn list_checkpoints(
        &self,
        from: NaiveDate,
        through: NaiveDate,
    ) -> BoxFuture<Result<Vec<StoredCheckpoint>, StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let rows = sqlx::query(
                "SELECT id, subject_id, tracking_date, checkpoint_id, review_version \
                 FROM checkpoints WHERE tracking_date >= ? AND tracking_date <= ? \
                 ORDER BY tracking_date, checkpoint_id",
            )
            .bind(from.to_string())
            .bind(through.to_string())
            .fetch_all(&pool)
            .await
            .map_err(failure)?;

            let mut checkpoints = Vec::with_capacity(rows.len());
            for row in rows {
                checkpoints.push(checkpoint_of(&pool, row).await?);
            }
            Ok(checkpoints)
        })
    }

    fn load_checkpoint(
        &self,
        checkpoint_record_id: String,
    ) -> BoxFuture<Result<Option<StoredCheckpoint>, StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id, subject_id, tracking_date, checkpoint_id, review_version \
                 FROM checkpoints WHERE id = ?",
            )
            .bind(&checkpoint_record_id)
            .fetch_optional(&pool)
            .await
            .map_err(failure)?;

            match row {
                Some(row) => Ok(Some(checkpoint_of(&pool, row).await?)),
                None => Ok(None),
            }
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

/// Reads a checkpoint with its candidates and its decisions.
async fn checkpoint_of(
    pool: &SqlitePool,
    row: sqlx::sqlite::SqliteRow,
) -> Result<StoredCheckpoint, StorageFailure> {
    let record: String = row.get("id");
    let candidates = load_candidates(pool, &record, None).await?;
    let decisions = load_decisions(pool, &record).await?;
    let discarded = discarded_values(pool, &record, &decisions).await?;

    Ok(StoredCheckpoint {
        checkpoint_record_id: record,
        subject_id: row.get("subject_id"),
        tracking_date: day(row.get("tracking_date"))?,
        checkpoint_id: row.get("checkpoint_id"),
        review_version: row.get::<i64, _>("review_version") as u64,
        candidates,
        discarded,
        decisions,
    })
}

/// Reads the candidates of a checkpoint, one per reading.
///
/// A candidate is the newest revision of a reading, so an edit replaces the candidate of
/// its reading and every other candidate of the checkpoint stays as it is. With a moment
/// the candidates of that moment are read, which is how the values of a discard are
/// found again.
async fn load_candidates(
    pool: &SqlitePool,
    checkpoint_record: &str,
    at: Option<&str>,
) -> Result<Vec<StoredCandidate>, StorageFailure> {
    let rows = match at {
        Some(moment) => {
            sqlx::query(
                "SELECT r.device_id AS device_id, d.label AS device_label, \
                 r.reading_id AS reading_id, rr.revision AS revision, \
                 rr.spo2_percent AS spo2_percent, rr.heart_rate_bpm AS heart_rate_bpm, \
                 rr.measured_at AS measured_at, rr.entered_time_zone AS entered_time_zone, \
                 rr.entered_offset_minutes AS entered_offset_minutes, \
                 rr.recorded_at AS recorded_at \
                 FROM readings r \
                 JOIN devices d ON d.id = r.device_id \
                 JOIN reading_revisions rr ON rr.device_id = r.device_id AND rr.reading_id = r.reading_id \
                 AND rr.revision = ( \
                     SELECT MAX(newer.revision) FROM reading_revisions newer \
                     WHERE newer.device_id = r.device_id AND newer.reading_id = r.reading_id \
                     AND newer.recorded_at <= ? \
                 ) \
                 WHERE r.checkpoint_id = ?",
            )
            .bind(moment)
            .bind(checkpoint_record)
            .fetch_all(pool)
            .await
            .map_err(failure)?
        }
        None => {
            sqlx::query(
                "SELECT r.device_id AS device_id, d.label AS device_label, \
                 r.reading_id AS reading_id, rr.revision AS revision, \
                 rr.spo2_percent AS spo2_percent, rr.heart_rate_bpm AS heart_rate_bpm, \
                 rr.measured_at AS measured_at, rr.entered_time_zone AS entered_time_zone, \
                 rr.entered_offset_minutes AS entered_offset_minutes, \
                 rr.recorded_at AS recorded_at \
                 FROM readings r \
                 JOIN devices d ON d.id = r.device_id \
                 JOIN reading_revisions rr ON rr.device_id = r.device_id AND rr.reading_id = r.reading_id \
                 AND rr.revision = ( \
                     SELECT MAX(newer.revision) FROM reading_revisions newer \
                     WHERE newer.device_id = r.device_id AND newer.reading_id = r.reading_id \
                 ) \
                 WHERE r.checkpoint_id = ?",
            )
            .bind(checkpoint_record)
            .fetch_all(pool)
            .await
            .map_err(failure)?
        }
    };

    let mut candidates = Vec::with_capacity(rows.len());
    for row in rows {
        candidates.push(StoredCandidate {
            device_id: row.get("device_id"),
            device_label: row.get("device_label"),
            reading_id: row.get("reading_id"),
            revision: row.get::<i64, _>("revision") as u32,
            measurement: measurement_from(
                row.get("spo2_percent"),
                row.get("heart_rate_bpm"),
                row.get("measured_at"),
                row.get("entered_time_zone"),
                row.get("entered_offset_minutes"),
            )?,
            recorded_at: moment(row.get("recorded_at"))?,
        });
    }
    Ok(candidates)
}

/// Reads the decisions of a checkpoint, oldest first.
async fn load_decisions(
    pool: &SqlitePool,
    checkpoint_record: &str,
) -> Result<Vec<StoredDecision>, StorageFailure> {
    let rows = sqlx::query(
        "SELECT id, reviewer_id, reviewer_label, action, candidate_reading_id, \
         spo2_percent, heart_rate_bpm, measured_at, entered_time_zone, \
         entered_offset_minutes, reviewed_version, decided_at \
         FROM review_decisions WHERE checkpoint_id = ? ORDER BY decided_at, id",
    )
    .bind(checkpoint_record)
    .fetch_all(pool)
    .await
    .map_err(failure)?;

    let mut decisions = Vec::with_capacity(rows.len());
    for row in rows {
        let action: String = row.get("action");
        let measurement = match row.get::<Option<f64>, _>("spo2_percent") {
            Some(spo2_percent) => Some(measurement_from(
                spo2_percent,
                row.get("heart_rate_bpm"),
                row.get("measured_at"),
                row.get("entered_time_zone"),
                row.get("entered_offset_minutes"),
            )?),
            None => None,
        };

        decisions.push(StoredDecision {
            id: row.get("id"),
            checkpoint_record_id: checkpoint_record.to_string(),
            reviewer_id: row.get("reviewer_id"),
            reviewer_label: row.get("reviewer_label"),
            action,
            candidate_reading_id: row.get("candidate_reading_id"),
            measurement,
            reviewed_version: row.get::<i64, _>("reviewed_version") as u64,
            decided_at: moment(row.get("decided_at"))?,
        });
    }
    Ok(decisions)
}

/// The values that were discarded, read from the candidates of the discard.
///
/// The discarded candidates are the ones that existed when the operator discarded them,
/// so they are read again at that moment.
async fn discarded_values(
    pool: &SqlitePool,
    checkpoint_record: &str,
    decisions: &[StoredDecision],
) -> Result<Vec<Measurement>, StorageFailure> {
    let Some(discard) = decisions
        .iter()
        .rev()
        .find(|decision| decision.action == "discard_all")
    else {
        return Ok(Vec::new());
    };

    let candidates =
        load_candidates(pool, checkpoint_record, Some(&stamp(discard.decided_at))).await?;
    Ok(candidates
        .into_iter()
        .map(|candidate| candidate.measurement)
        .collect())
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

/// The identity of a checkpoint row, for the messages of the service.
pub fn checkpoint_uuid(record: &str) -> Option<Uuid> {
    Uuid::parse_str(record).ok()
}
