//! The ingestion of reading batches from a paired phone.
//!
//! The phone proves itself with its upload credential, which only covers the ingestion.
//! The batch is checked before anything is written: an empty batch, a batch that is too
//! large and a batch that carries the same reading and revision twice are refused whole.
//! A measurement that is not usable is refused on its own, so the rest of the batch still
//! reaches the database.

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, Utc};
use spo2_tracker_domain::checkpoint::{CheckpointId, CheckpointKey};
use spo2_tracker_domain::measurement::{HeartRate, Measurement, SpO2};
use spo2_tracker_domain::reconciliation::OutcomeStatus;
use uuid::Uuid;

use super::auth::hash_token;
use super::checkpoints;
use super::ports::{IngestionStore, StorageFailure, StoredCheckpoint};

/// The most revisions one batch may carry.
pub const MAXIMUM_BATCH_SIZE: usize = 100;

/// Why a batch was refused before anything was written.
#[derive(Debug)]
pub enum IngestionError {
    /// The batch itself is not usable.
    InvalidRequest(String),
    /// The batch carries more revisions than the service accepts.
    TooLarge,
    /// The credential of the device is missing, unknown or revoked.
    Unauthorized(String),
    /// The store failed.
    Storage(StorageFailure),
}

impl std::fmt::Display for IngestionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IngestionError::InvalidRequest(detail) => {
                write!(formatter, "the batch is not usable: {detail}")
            }
            IngestionError::TooLarge => write!(formatter, "the batch is too large"),
            IngestionError::Unauthorized(detail) => {
                write!(formatter, "the credential is refused: {detail}")
            }
            IngestionError::Storage(failure) => write!(formatter, "{failure}"),
        }
    }
}

impl std::error::Error for IngestionError {}

/// The values of a measurement as they arrive.
#[derive(Debug, Clone, PartialEq)]
pub struct MeasurementRequest {
    pub spo2_percent: f64,
    pub heart_rate_bpm: i64,
    pub measured_at: DateTime<Utc>,
    pub entered_time_zone: String,
    pub entered_offset_minutes: i32,
}

/// One reading revision of a batch.
#[derive(Debug, Clone, PartialEq)]
pub struct RevisionRequest {
    pub reading_id: Uuid,
    pub revision: u32,
    pub tracking_date: NaiveDate,
    pub checkpoint_id: CheckpointId,
    pub measurement: MeasurementRequest,
}

/// The receipt of one revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadReceipt {
    pub reading_id: Uuid,
    pub revision: u32,
    pub status: ReceiptStatus,
}

/// The state of a checkpoint after a batch was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckpointState {
    /// The row of the checkpoint in the database.
    pub checkpoint_record_id: Uuid,
    pub tracking_date: NaiveDate,
    pub checkpoint_id: CheckpointId,
    /// The outcome the domain derives from the candidates of the checkpoint.
    pub status: OutcomeStatus,
}

/// What a batch left behind.
#[derive(Debug, Clone, PartialEq)]
pub struct IngestResult {
    /// One receipt per item of the batch, in the order of the batch.
    pub receipts: Vec<UploadReceipt>,
    /// The checkpoints the batch touched and the outcome they have now.
    pub checkpoints: Vec<CheckpointState>,
}

/// The outcome of one revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiptStatus {
    /// The revision advances the reading.
    Stored,
    /// The very same revision was stored before.
    Duplicate,
    /// The revision is older than the newest one of the reading.
    Superseded,
    /// The revision is refused.
    Rejected(ItemError),
}

/// The errors of a refused revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemError {
    RevisionPayloadMismatch,
    ReadingCheckpointMismatch,
    InvalidMeasurement,
}

/// One item of a prepared batch.
#[derive(Debug, Clone)]
pub enum PreparedItem {
    /// A revision that can be stored.
    Revision {
        device_id: Uuid,
        reading_id: Uuid,
        revision: u32,
        checkpoint: CheckpointKey,
        measurement: Measurement,
    },
    /// An item that is refused on its own.
    Rejected {
        reading_id: Uuid,
        revision: u32,
        error: ItemError,
    },
}

/// The ingestion of reading batches.
pub struct Ingestion<S> {
    store: S,
}

impl<S: IngestionStore> Ingestion<S> {
    pub fn new(store: S) -> Self {
        Self { store }
    }

    /// Checks the credential of the device and prepares the batch.
    ///
    /// The subject of the device decides the checkpoint of every revision, so a phone can
    /// only upload for the subject it was paired with.
    pub async fn prepare(
        &self,
        token: &str,
        readings: Vec<RevisionRequest>,
    ) -> Result<Vec<PreparedItem>, IngestionError> {
        if readings.is_empty() {
            return Err(IngestionError::InvalidRequest(
                "the batch carries no reading".to_string(),
            ));
        }
        if readings.len() > MAXIMUM_BATCH_SIZE {
            return Err(IngestionError::TooLarge);
        }

        let mut keys = HashSet::new();
        for reading in &readings {
            if reading.revision == 0 {
                return Err(IngestionError::InvalidRequest(
                    "the revision number must be positive".to_string(),
                ));
            }
            if !keys.insert((reading.reading_id, reading.revision)) {
                return Err(IngestionError::InvalidRequest(
                    "the batch carries a reading and revision twice".to_string(),
                ));
            }
        }

        let device = self
            .store
            .load_device_by_token(hash_token(token))
            .await
            .map_err(IngestionError::Storage)?;
        let Some(device) = device else {
            return Err(IngestionError::Unauthorized(
                "the credential is unknown".to_string(),
            ));
        };
        if device.revoked_at.is_some() {
            return Err(IngestionError::Unauthorized(
                "the credential was revoked".to_string(),
            ));
        }
        let subject_id = Uuid::parse_str(&device.subject_id).map_err(|_| {
            IngestionError::Storage(StorageFailure::new(
                "the subject of the device is not an id",
            ))
        })?;
        let device_id = Uuid::parse_str(&device.id)
            .map_err(|_| IngestionError::Storage(StorageFailure::new("the device is not an id")))?;

        let mut items = Vec::with_capacity(readings.len());
        for reading in readings {
            match measurement_of(&reading.measurement) {
                Ok(measurement) => items.push(PreparedItem::Revision {
                    device_id,
                    reading_id: reading.reading_id,
                    revision: reading.revision,
                    checkpoint: CheckpointKey::new(
                        subject_id,
                        reading.tracking_date,
                        reading.checkpoint_id,
                    ),
                    measurement,
                }),
                Err(_) => items.push(PreparedItem::Rejected {
                    reading_id: reading.reading_id,
                    revision: reading.revision,
                    error: ItemError::InvalidMeasurement,
                }),
            }
        }
        Ok(items)
    }

    /// Writes the batch in one transaction and answers with one receipt per item.
    ///
    /// The state of the checkpoints follows from the facts the store holds, so the answer
    /// of an upload agrees with the review of the same checkpoint.
    pub async fn ingest(&self, items: Vec<PreparedItem>) -> Result<IngestResult, IngestionError> {
        let batch = self
            .store
            .ingest(items)
            .await
            .map_err(IngestionError::Storage)?;

        let mut checkpoints = Vec::with_capacity(batch.checkpoints.len());
        for stored in &batch.checkpoints {
            checkpoints.push(checkpoint_state(stored)?);
        }

        Ok(IngestResult {
            receipts: batch.receipts,
            checkpoints,
        })
    }
}

/// Why a measurement is not usable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidMeasurement {
    pub reason: String,
}

impl std::fmt::Display for InvalidMeasurement {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "the measurement is not usable: {}", self.reason)
    }
}

impl std::error::Error for InvalidMeasurement {}

/// The state of a checkpoint, as the domain derives it from the facts.
fn checkpoint_state(stored: &StoredCheckpoint) -> Result<CheckpointState, IngestionError> {
    let status = checkpoints::outcome_status(stored)
        .map_err(|failure| IngestionError::Storage(StorageFailure::new(failure.reason)))?;

    Ok(CheckpointState {
        checkpoint_record_id: checkpoints::parse_uuid(&stored.checkpoint_record_id)
            .map_err(|failure| IngestionError::Storage(StorageFailure::new(failure.reason)))?,
        tracking_date: stored.tracking_date,
        checkpoint_id: checkpoints::parse_checkpoint(&stored.checkpoint_id)
            .map_err(|failure| IngestionError::Storage(StorageFailure::new(failure.reason)))?,
        status,
    })
}

/// Turns the values that arrived into a measurement of the domain.
///
/// The time zone has to be known and the offset has to belong to it, otherwise the
/// measurement is not usable.
pub fn measurement_of(request: &MeasurementRequest) -> Result<Measurement, InvalidMeasurement> {
    let zone = request
        .entered_time_zone
        .parse::<chrono_tz::Tz>()
        .map_err(|error| InvalidMeasurement {
            reason: format!("the time zone is unknown: {error}"),
        })?;
    let beats = u16::try_from(request.heart_rate_bpm).map_err(|_| InvalidMeasurement {
        reason: "the heart rate is not a number of beats".to_string(),
    })?;
    let saturation = SpO2::new(request.spo2_percent).map_err(|error| InvalidMeasurement {
        reason: error.to_string(),
    })?;
    let heart_rate = HeartRate::new(beats).map_err(|error| InvalidMeasurement {
        reason: error.to_string(),
    })?;
    Measurement::new(
        saturation,
        heart_rate,
        request.measured_at,
        zone,
        request.entered_offset_minutes,
    )
    .map_err(|error| InvalidMeasurement {
        reason: error.to_string(),
    })
}
