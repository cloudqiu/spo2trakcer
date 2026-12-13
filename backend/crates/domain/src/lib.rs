//! Domain vocabulary and rules for the SpO₂ tracker.
//!
//! This crate is the boundary. It depends on neither the HTTP layer nor the storage layer,
//! so the service can change its adapters without touching the rules. The types mirror the
//! Android domain model so both applications speak the same language.

pub mod checkpoint;
pub mod ingestion;
pub mod measurement;
pub mod pairing;
pub mod reading;
pub mod reconciliation;
pub mod subject;

pub use checkpoint::{CheckpointId, CheckpointKey};
pub use ingestion::{KnownReading, Rejection, RevisionOutcome, StoredRevision};
pub use measurement::{HeartRate, Measurement, MeasurementError, ReadingField, SpO2};
pub use pairing::{
    ClaimDecision, ClaimRefusal, DeviceOperation, DevicePrivilege, KnownDevice, PairingCode,
    PairingQr, PAIRING_CODE_LIFETIME_SECONDS, PAIRING_QR_VERSION,
};
pub use reading::{ReadingRevision, RevisionError};
pub use reconciliation::{
    AcceptedReading, AcceptedSource, Candidate, CandidateError, Checkpoint, CheckpointOutcome,
    IgnoredReason, OutcomeStatus, ReviewDecision, ReviewError, ReviewSelection, ReviewVersion,
    SubmissionOutcome,
};
pub use subject::Subject;
