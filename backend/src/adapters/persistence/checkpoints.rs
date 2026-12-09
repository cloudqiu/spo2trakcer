//! The facts of a checkpoint: its row, its candidates and its decisions.
//!
//! Both the ingestion and the review read the checkpoint through this module, so both
//! answer with the same state. The outcome of a checkpoint follows from these facts by
//! the domain rules, so the database never stores a second copy of it.

use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use sqlx::{Row, SqliteConnection};

use spo2_tracker_domain::measurement::{HeartRate, Measurement, SpO2};

use crate::application::ports::{
    StorageFailure, StoredCandidate, StoredCheckpoint, StoredDecision,
};

/// Turns a database failure into a storage failure.
pub fn failure(error: sqlx::Error) -> StorageFailure {
    StorageFailure::new(error.to_string())
}

/// Reads a stored moment.
pub fn moment(value: String) -> Result<DateTime<Utc>, StorageFailure> {
    DateTime::parse_from_rfc3339(&value)
        .map(|stored| stored.with_timezone(&Utc))
        .map_err(|error| StorageFailure::new(format!("the stored time is not a moment: {error}")))
}

/// Reads a stored day.
pub fn day(value: String) -> Result<NaiveDate, StorageFailure> {
    NaiveDate::parse_from_str(&value, "%Y-%m-%d")
        .map_err(|error| StorageFailure::new(format!("the stored day is not a date: {error}")))
}

/// Rebuilds a measurement out of the values the database holds.
pub fn measurement_from(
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
pub fn stamp(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Loads the checkpoints of the subject in a range of tracking dates.
///
/// The service tracks one subject, so every checkpoint of the range belongs to it.
pub async fn load_checkpoints(
    connection: &mut SqliteConnection,
    from: NaiveDate,
    through: NaiveDate,
) -> Result<Vec<StoredCheckpoint>, StorageFailure> {
    let rows = sqlx::query(
        "SELECT id, subject_id, tracking_date, checkpoint_id, review_version \
         FROM checkpoints WHERE tracking_date >= ? AND tracking_date <= ? \
         ORDER BY tracking_date, checkpoint_id",
    )
    .bind(from.to_string())
    .bind(through.to_string())
    .fetch_all(&mut *connection)
    .await
    .map_err(failure)?;

    let mut checkpoints = Vec::with_capacity(rows.len());
    for row in rows {
        checkpoints.push(checkpoint_of(connection, row).await?);
    }
    Ok(checkpoints)
}

/// Loads one checkpoint with its candidates and its decisions.
pub async fn load_checkpoint(
    connection: &mut SqliteConnection,
    record: &str,
) -> Result<Option<StoredCheckpoint>, StorageFailure> {
    let row = sqlx::query(
        "SELECT id, subject_id, tracking_date, checkpoint_id, review_version \
         FROM checkpoints WHERE id = ?",
    )
    .bind(record)
    .fetch_optional(&mut *connection)
    .await
    .map_err(failure)?;

    match row {
        Some(row) => Ok(Some(checkpoint_of(connection, row).await?)),
        None => Ok(None),
    }
}

/// Reads a checkpoint with its candidates and its decisions.
async fn checkpoint_of(
    connection: &mut SqliteConnection,
    row: sqlx::sqlite::SqliteRow,
) -> Result<StoredCheckpoint, StorageFailure> {
    let record: String = row.get("id");
    let candidates = load_candidates(connection, &record, None).await?;
    let decisions = load_decisions(connection, &record).await?;
    let discarded = discarded_values(connection, &record, &decisions).await?;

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

/// Loads the candidates of a checkpoint, one per reading.
///
/// A candidate is the newest revision of a reading, so an edit replaces the candidate of
/// its reading and every other candidate of the checkpoint stays as it is. With a moment
/// the candidates of that moment are read, which is how the values of a discard are
/// found again.
pub async fn load_candidates(
    connection: &mut SqliteConnection,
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
                     AND newer.recorded_at < ? \
                 ) \
                 WHERE r.checkpoint_id = ?",
            )
            .bind(moment)
            .bind(checkpoint_record)
            .fetch_all(&mut *connection)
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
            .fetch_all(&mut *connection)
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

/// Loads the decisions of a checkpoint, oldest first.
pub async fn load_decisions(
    connection: &mut SqliteConnection,
    checkpoint_record: &str,
) -> Result<Vec<StoredDecision>, StorageFailure> {
    let rows = sqlx::query(
        "SELECT id, reviewer_id, reviewer_label, action, candidate_reading_id, \
         spo2_percent, heart_rate_bpm, measured_at, entered_time_zone, \
         entered_offset_minutes, reviewed_version, decided_at \
         FROM review_decisions WHERE checkpoint_id = ? ORDER BY decided_at, id",
    )
    .bind(checkpoint_record)
    .fetch_all(&mut *connection)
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
/// so they are read again at that moment. A revision that was recorded in the same
/// millisecond as the decision counts as a later one, so it can still reopen the review.
pub async fn discarded_values(
    connection: &mut SqliteConnection,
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

    let candidates = load_candidates(
        connection,
        checkpoint_record,
        Some(&stamp(discard.decided_at)),
    )
    .await?;
    Ok(candidates
        .into_iter()
        .map(|candidate| candidate.measurement)
        .collect())
}
