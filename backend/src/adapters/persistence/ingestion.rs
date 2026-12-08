//! The repository that writes reading batches.
//!
//! The whole batch is written in one transaction: either every item of it lands or none
//! of them does, and the receipts answer for every item after the commit. The revisions
//! are immutable, so an exact retry is recognised and an older revision only joins the
//! history.
//!
//! Every stored reading is a candidate of its checkpoint. The outcome of that checkpoint
//! is derived from its candidates by the domain rules, so a conflicting candidate moves
//! the checkpoint into review instead of the backend choosing between the phones.

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use sqlx::{Row, SqliteConnection, SqlitePool};
use uuid::Uuid;

use spo2_tracker_domain::checkpoint::{CheckpointId, CheckpointKey};
use spo2_tracker_domain::ingestion::{
    decide_revision, KnownReading, Rejection, RevisionOutcome, StoredRevision,
};
use spo2_tracker_domain::measurement::{HeartRate, Measurement, SpO2};
use spo2_tracker_domain::reading::ReadingRevision;
use spo2_tracker_domain::reconciliation::{Candidate, Checkpoint};

use crate::application::ingestion::{
    CheckpointState, IngestResult, ItemError, PreparedItem, ReceiptStatus, UploadReceipt,
};
use crate::application::ports::{BoxFuture, IngestionStore, StorageFailure, StoredDevice};

/// The SQLite backed repository of the reading batches.
#[derive(Clone)]
pub struct SqliteIngestionStore {
    pool: SqlitePool,
}

impl SqliteIngestionStore {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

/// Turns a database failure into a storage failure.
fn failure(error: sqlx::Error) -> StorageFailure {
    StorageFailure::new(error.to_string())
}

/// The current moment, with the precision the facts are stored in.
fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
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

/// Keeps every checkpoint once, in the order it was touched.
fn distinct(keys: Vec<CheckpointKey>) -> Vec<CheckpointKey> {
    let mut seen = HashSet::new();
    keys.into_iter().filter(|key| seen.insert(*key)).collect()
}

/// The reason of a refused revision, in the vocabulary of the application layer.
fn item_error(rejection: Rejection) -> ItemError {
    match rejection {
        Rejection::RevisionPayloadMismatch => ItemError::RevisionPayloadMismatch,
        Rejection::ReadingCheckpointMismatch => ItemError::ReadingCheckpointMismatch,
        Rejection::InvalidMeasurement => ItemError::InvalidMeasurement,
    }
}

impl IngestionStore for SqliteIngestionStore {
    fn load_device_by_token(
        &self,
        token_hash: String,
    ) -> BoxFuture<Result<Option<StoredDevice>, StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id, subject_id, label, upload_token_hash, created_at, revoked_at \
                 FROM devices WHERE upload_token_hash = ?",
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

    fn ingest(&self, items: Vec<PreparedItem>) -> BoxFuture<Result<IngestResult, StorageFailure>> {
        let pool = self.pool.clone();
        Box::pin(async move {
            let mut connection = pool.acquire().await.map_err(failure)?;

            // The write lock is taken before the batch is read, so a parallel batch waits
            // for it instead of failing on a stale snapshot.
            sqlx::query("BEGIN IMMEDIATE")
                .execute(&mut *connection)
                .await
                .map_err(failure)?;

            match write_batch(&mut connection, items).await {
                Ok(result) => {
                    if let Err(error) = sqlx::query("COMMIT").execute(&mut *connection).await {
                        let _ = sqlx::query("ROLLBACK").execute(&mut *connection).await;
                        return Err(failure(error));
                    }
                    Ok(result)
                }
                Err(failure) => {
                    let _ = sqlx::query("ROLLBACK").execute(&mut *connection).await;
                    Err(failure)
                }
            }
        })
    }
}

/// Writes the prepared batch in one transaction.
///
/// The batch lands completely or not at all, and the receipts answer for every item of it.
async fn write_batch(
    connection: &mut SqliteConnection,
    items: Vec<PreparedItem>,
) -> Result<IngestResult, StorageFailure> {
    let mut receipts = Vec::with_capacity(items.len());
    let mut touched: Vec<CheckpointKey> = Vec::new();

    for item in items {
        match item {
            PreparedItem::Rejected {
                reading_id,
                revision,
                error,
            } => receipts.push(UploadReceipt {
                reading_id,
                revision,
                status: ReceiptStatus::Rejected(error),
            }),
            PreparedItem::Revision {
                device_id,
                reading_id,
                revision,
                checkpoint,
                measurement,
            } => {
                let outcome = store_revision(
                    connection,
                    device_id,
                    reading_id,
                    revision,
                    checkpoint,
                    measurement,
                )
                .await?;
                if let Some(stored) = outcome.checkpoint {
                    touched.push(stored);
                }
                if outcome.advanced {
                    // The candidate of the checkpoint changed, so its review version moves
                    // and a reviewer has to load the checkpoint again.
                    advance_review_version(connection, &checkpoint).await?;
                }
                receipts.push(outcome.receipt);
            }
        }
    }

    // The outcome of every checkpoint the batch touched follows from its candidates, so a
    // conflicting candidate moves the checkpoint into review.
    let mut checkpoints = Vec::new();
    for key in distinct(touched) {
        checkpoints.push(checkpoint_state(connection, &key).await?);
    }

    Ok(IngestResult {
        receipts,
        checkpoints,
    })
}
/// What one revision did.
struct StoredOutcome {
    /// The receipt the phone receives.
    receipt: UploadReceipt,
    /// The checkpoint the reading belongs to, when the revision was not refused.
    checkpoint: Option<CheckpointKey>,
    /// Whether the revision advanced the reading.
    advanced: bool,
}

/// Writes one revision and answers with its receipt.
async fn store_revision(
    connection: &mut SqliteConnection,
    device_id: Uuid,
    reading_id: Uuid,
    revision: u32,
    checkpoint: CheckpointKey,
    measurement: Measurement,
) -> Result<StoredOutcome, StorageFailure> {
    let device = device_id.to_string();
    let reading = reading_id.to_string();

    let known = known_reading(connection, &device, &reading).await?;
    let repeated = repeated_revision(connection, &device, &reading, revision).await?;

    let incoming = ReadingRevision::new(reading_id, checkpoint, revision, measurement)
        .map_err(|error| StorageFailure::new(error.to_string()))?;

    let outcome = decide_revision(&known, &incoming, repeated.as_ref());
    let mut stored_checkpoint = match &known {
        KnownReading::Existing { checkpoint, .. } => Some(*checkpoint),
        KnownReading::Unknown => None,
    };

    let (status, advanced) = match outcome {
        RevisionOutcome::Duplicate => (ReceiptStatus::Duplicate, false),
        RevisionOutcome::Superseded => {
            // The older revision joins the history and leaves the candidate alone.
            let inserted =
                insert_revision(connection, &device, &reading, revision, &incoming).await?;
            if inserted {
                (ReceiptStatus::Superseded, false)
            } else {
                // A parallel batch stored the same revision first.
                match repeated_revision(connection, &device, &reading, revision).await? {
                    Some(stored) if stored.measurement.same_reading_as(incoming.measurement()) => {
                        (ReceiptStatus::Duplicate, false)
                    }
                    _ => (
                        ReceiptStatus::Rejected(ItemError::RevisionPayloadMismatch),
                        false,
                    ),
                }
            }
        }
        RevisionOutcome::Rejected(rejection) => {
            (ReceiptStatus::Rejected(item_error(rejection)), false)
        }
        RevisionOutcome::Stored => {
            if matches!(known, KnownReading::Unknown) {
                let record = ensure_checkpoint(connection, &checkpoint).await?;
                sqlx::query(
                    "INSERT INTO readings (device_id, reading_id, checkpoint_id, created_at) \
                     VALUES (?, ?, ?, ?) \
                     ON CONFLICT (device_id, reading_id) DO NOTHING",
                )
                .bind(&device)
                .bind(&reading)
                .bind(&record)
                .bind(now())
                .execute(&mut *connection)
                .await
                .map_err(failure)?;

                // A parallel batch may have placed the reading in another checkpoint.
                let placed = reading_checkpoint(connection, &device, &reading).await?;
                if placed != checkpoint {
                    return Ok(StoredOutcome {
                        receipt: UploadReceipt {
                            reading_id,
                            revision,
                            status: ReceiptStatus::Rejected(ItemError::ReadingCheckpointMismatch),
                        },
                        checkpoint: None,
                        advanced: false,
                    });
                }
                stored_checkpoint = Some(checkpoint);
            }

            let inserted =
                insert_revision(connection, &device, &reading, revision, &incoming).await?;
            if inserted {
                (ReceiptStatus::Stored, true)
            } else {
                // A parallel batch stored the same revision first.
                match repeated_revision(connection, &device, &reading, revision).await? {
                    Some(stored) if stored.measurement.same_reading_as(incoming.measurement()) => {
                        (ReceiptStatus::Duplicate, false)
                    }
                    _ => (
                        ReceiptStatus::Rejected(ItemError::RevisionPayloadMismatch),
                        false,
                    ),
                }
            }
        }
    };

    let checkpoint = match status {
        ReceiptStatus::Rejected(_) => None,
        _ => stored_checkpoint,
    };

    Ok(StoredOutcome {
        receipt: UploadReceipt {
            reading_id,
            revision,
            status,
        },
        checkpoint,
        advanced,
    })
}

/// Reads what the store knows about the reading.
async fn known_reading(
    connection: &mut SqliteConnection,
    device: &str,
    reading: &str,
) -> Result<KnownReading, StorageFailure> {
    let row =
        sqlx::query("SELECT checkpoint_id FROM readings WHERE device_id = ? AND reading_id = ?")
            .bind(device)
            .bind(reading)
            .fetch_optional(&mut *connection)
            .await
            .map_err(failure)?;

    let Some(row) = row else {
        return Ok(KnownReading::Unknown);
    };

    let checkpoint = checkpoint_key(connection, &row.get::<String, _>("checkpoint_id")).await?;
    let current = sqlx::query_scalar::<_, Option<i64>>(
        "SELECT MAX(revision) FROM reading_revisions WHERE device_id = ? AND reading_id = ?",
    )
    .bind(device)
    .bind(reading)
    .fetch_one(&mut *connection)
    .await
    .map_err(failure)?;

    Ok(KnownReading::Existing {
        current_revision: current.unwrap_or_default() as u32,
        checkpoint,
    })
}

/// Reads the checkpoint a stored reading belongs to.
async fn reading_checkpoint(
    connection: &mut SqliteConnection,
    device: &str,
    reading: &str,
) -> Result<CheckpointKey, StorageFailure> {
    let row =
        sqlx::query("SELECT checkpoint_id FROM readings WHERE device_id = ? AND reading_id = ?")
            .bind(device)
            .bind(reading)
            .fetch_one(&mut *connection)
            .await
            .map_err(failure)?;

    checkpoint_key(connection, &row.get::<String, _>("checkpoint_id")).await
}

/// Reads the checkpoint a stored row stands for.
async fn checkpoint_key(
    connection: &mut SqliteConnection,
    record: &str,
) -> Result<CheckpointKey, StorageFailure> {
    let row = sqlx::query(
        "SELECT subject_id, tracking_date, checkpoint_id FROM checkpoints WHERE id = ?",
    )
    .bind(record)
    .fetch_one(&mut *connection)
    .await
    .map_err(failure)?;

    let subject_id = Uuid::parse_str(&row.get::<String, _>("subject_id")).map_err(|error| {
        StorageFailure::new(format!("the stored subject is not an id: {error}"))
    })?;
    let tracking_date = day(row.get("tracking_date"))?;
    let slot =
        CheckpointId::from_code(&row.get::<String, _>("checkpoint_id")).ok_or_else(|| {
            StorageFailure::new("the stored checkpoint is not a known slot".to_string())
        })?;

    Ok(CheckpointKey::new(subject_id, tracking_date, slot))
}

/// Reads the revision that was stored before, when it was.
async fn repeated_revision(
    connection: &mut SqliteConnection,
    device: &str,
    reading: &str,
    revision: u32,
) -> Result<Option<StoredRevision>, StorageFailure> {
    let row = sqlx::query(
        "SELECT revision, spo2_percent, heart_rate_bpm, measured_at, entered_time_zone, entered_offset_minutes \
         FROM reading_revisions WHERE device_id = ? AND reading_id = ? AND revision = ?",
    )
    .bind(device)
    .bind(reading)
    .bind(revision as i64)
    .fetch_optional(&mut *connection)
    .await
    .map_err(failure)?;

    let Some(row) = row else {
        return Ok(None);
    };

    let measurement = measurement_from(
        row.get("spo2_percent"),
        row.get("heart_rate_bpm"),
        row.get("measured_at"),
        row.get("entered_time_zone"),
        row.get("entered_offset_minutes"),
    )?;

    Ok(Some(StoredRevision {
        revision: row.get::<i64, _>("revision") as u32,
        measurement,
    }))
}

/// Finds or creates the checkpoint of a reading.
async fn ensure_checkpoint(
    connection: &mut SqliteConnection,
    checkpoint: &CheckpointKey,
) -> Result<String, StorageFailure> {
    let now = now();
    sqlx::query(
        "INSERT INTO checkpoints (id, subject_id, tracking_date, checkpoint_id, review_version, created_at, updated_at) \
         VALUES (?, ?, ?, ?, 1, ?, ?) \
         ON CONFLICT (subject_id, tracking_date, checkpoint_id) DO NOTHING",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(checkpoint.subject_id().to_string())
    .bind(checkpoint.tracking_date().to_string())
    .bind(checkpoint.checkpoint_id().code())
    .bind(&now)
    .bind(&now)
    .execute(&mut *connection)
    .await
    .map_err(failure)?;

    checkpoint_record(connection, checkpoint).await
}

/// Reads the row of a checkpoint.
async fn checkpoint_record(
    connection: &mut SqliteConnection,
    checkpoint: &CheckpointKey,
) -> Result<String, StorageFailure> {
    let row = sqlx::query(
        "SELECT id FROM checkpoints WHERE subject_id = ? AND tracking_date = ? AND checkpoint_id = ?",
    )
    .bind(checkpoint.subject_id().to_string())
    .bind(checkpoint.tracking_date().to_string())
    .bind(checkpoint.checkpoint_id().code())
    .fetch_one(&mut *connection)
    .await
    .map_err(failure)?;

    Ok(row.get("id"))
}

/// Moves the review version of a checkpoint, because its candidates changed.
async fn advance_review_version(
    connection: &mut SqliteConnection,
    checkpoint: &CheckpointKey,
) -> Result<(), StorageFailure> {
    sqlx::query(
        "UPDATE checkpoints SET review_version = review_version + 1, updated_at = ? \
         WHERE subject_id = ? AND tracking_date = ? AND checkpoint_id = ?",
    )
    .bind(now())
    .bind(checkpoint.subject_id().to_string())
    .bind(checkpoint.tracking_date().to_string())
    .bind(checkpoint.checkpoint_id().code())
    .execute(&mut *connection)
    .await
    .map_err(failure)?;
    Ok(())
}

/// Reads the candidates of a checkpoint, one per reading.
///
/// A candidate is the newest revision of a reading, so an edit replaces the candidate of
/// its reading and every other candidate of the checkpoint stays as it is.
async fn load_candidates(
    connection: &mut SqliteConnection,
    checkpoint_record: &str,
) -> Result<Vec<Candidate>, StorageFailure> {
    let rows = sqlx::query(
        "SELECT r.device_id AS device_id, r.reading_id AS reading_id, rr.revision AS revision, \
         rr.spo2_percent AS spo2_percent, rr.heart_rate_bpm AS heart_rate_bpm, \
         rr.measured_at AS measured_at, rr.entered_time_zone AS entered_time_zone, \
         rr.entered_offset_minutes AS entered_offset_minutes \
         FROM readings r \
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
    .map_err(failure)?;

    let mut candidates = Vec::with_capacity(rows.len());
    for row in rows {
        let reading_id = Uuid::parse_str(&row.get::<String, _>("reading_id")).map_err(|error| {
            StorageFailure::new(format!("the stored reading is not an id: {error}"))
        })?;
        let device_id = Uuid::parse_str(&row.get::<String, _>("device_id")).map_err(|error| {
            StorageFailure::new(format!("the stored device is not an id: {error}"))
        })?;
        let measurement = measurement_from(
            row.get("spo2_percent"),
            row.get("heart_rate_bpm"),
            row.get("measured_at"),
            row.get("entered_time_zone"),
            row.get("entered_offset_minutes"),
        )?;
        let candidate = Candidate::new(
            reading_id,
            device_id,
            row.get::<i64, _>("revision") as u32,
            measurement,
        )
        .map_err(|error| StorageFailure::new(error.to_string()))?;
        candidates.push(candidate);
    }

    Ok(candidates)
}

/// The state of a checkpoint, with the outcome its candidates lead to.
async fn checkpoint_state(
    connection: &mut SqliteConnection,
    checkpoint: &CheckpointKey,
) -> Result<CheckpointState, StorageFailure> {
    let record = checkpoint_record(connection, checkpoint).await?;
    let candidates = load_candidates(connection, &record).await?;
    let outcome = Checkpoint::outcome_of(&candidates);

    Ok(CheckpointState {
        checkpoint_record_id: Uuid::parse_str(&record).map_err(|error| {
            StorageFailure::new(format!("the checkpoint row is not an id: {error}"))
        })?,
        tracking_date: checkpoint.tracking_date(),
        checkpoint_id: checkpoint.checkpoint_id(),
        status: outcome.status(),
    })
}

/// Stores one revision and reports whether the row was new.
async fn insert_revision(
    connection: &mut SqliteConnection,
    device: &str,
    reading: &str,
    revision: u32,
    incoming: &ReadingRevision,
) -> Result<bool, StorageFailure> {
    let measurement = incoming.measurement();
    let result = sqlx::query(
        "INSERT INTO reading_revisions (device_id, reading_id, revision, spo2_percent, heart_rate_bpm, \
         measured_at, entered_time_zone, entered_offset_minutes, recorded_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT (device_id, reading_id, revision) DO NOTHING",
    )
    .bind(device)
    .bind(reading)
    .bind(revision as i64)
    .bind(measurement.spo2().percent())
    .bind(measurement.heart_rate().beats_per_minute() as i64)
    .bind(
        measurement
            .measured_at()
            .to_rfc3339_opts(SecondsFormat::AutoSi, true),
    )
    .bind(measurement.entered_zone().name())
    .bind(measurement.entered_offset_minutes())
    .bind(now())
    .execute(&mut *connection)
    .await
    .map_err(failure)?;
    Ok(result.rows_affected() == 1)
}
