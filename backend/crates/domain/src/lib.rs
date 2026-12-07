//! Domain vocabulary and rules for the SpO₂ tracker.
//!
//! This crate is the boundary. It depends on neither the HTTP layer nor the storage layer,
//! so the service can change its adapters without touching the rules. The types mirror the
//! Android domain model so both applications speak the same language.

pub mod checkpoint;
pub mod measurement;
pub mod reading;
pub mod reconciliation;
pub mod subject;

pub use checkpoint::{CheckpointId, CheckpointKey};
pub use measurement::{HeartRate, Measurement, MeasurementError, SpO2};
pub use reading::{ReadingRevision, RevisionError};
pub use reconciliation::{
    AcceptedReading, AcceptedSource, Candidate, CandidateError, Checkpoint, CheckpointOutcome,
    IgnoredReason, OutcomeStatus, ReviewDecision, ReviewError, ReviewSelection, ReviewVersion,
    SubmissionOutcome,
};
pub use subject::Subject;
