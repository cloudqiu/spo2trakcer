//! The trends of the checkpoints.
//!
//! A trend is the outcome of every checkpoint of every day of a range. A day with an
//! accepted reading contributes its values to the graph, a day that waits for a decision is
//! marked, and a day without an outcome is a gap.
//!
//! The state of a checkpoint comes from the shared derivation, so the trends and the
//! review always answer the same about the same checkpoint.

use chrono::NaiveDate;

use spo2_tracker_domain::checkpoint::CheckpointId;
use spo2_tracker_domain::measurement::Measurement;
use spo2_tracker_domain::reconciliation::{AcceptedSource, CheckpointOutcome};

use super::checkpoints::domain_checkpoint;
use super::ports::{ReviewStore, StorageFailure, StoredCheckpoint};

/// The most days a range of tracking dates may cover.
pub const MAXIMUM_RANGE_DAYS: i64 = 366;

/// Why a trend query was refused.
#[derive(Debug)]
pub enum TrendError {
    /// The request itself is not usable.
    InvalidRequest(String),
    /// The store failed.
    Storage(StorageFailure),
}

impl std::fmt::Display for TrendError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TrendError::InvalidRequest(detail) => {
                write!(formatter, "the request is not usable: {detail}")
            }
            TrendError::Storage(failure) => write!(formatter, "{failure}"),
        }
    }
}

impl std::error::Error for TrendError {}

/// The outcome of one checkpoint of one day.
#[derive(Debug, Clone, PartialEq)]
pub enum TrendOutcome {
    /// A reading of a phone was accepted.
    Device { measurement: Measurement },
    /// The operator entered a replacement.
    Manual { measurement: Measurement },
    /// The checkpoint waits for a decision.
    Unresolved,
    /// The readings were discarded, so the checkpoint is a gap.
    Discarded,
    /// No reading arrived.
    Missing,
}

impl TrendOutcome {
    /// The measurement of the outcome, when it has one.
    pub fn measurement(&self) -> Option<&Measurement> {
        match self {
            TrendOutcome::Device { measurement } | TrendOutcome::Manual { measurement } => {
                Some(measurement)
            }
            TrendOutcome::Unresolved | TrendOutcome::Discarded | TrendOutcome::Missing => None,
        }
    }

    /// Whether the outcome leaves a gap in the graph.
    ///
    /// A discarded checkpoint and a checkpoint without a reading are gaps, and a
    /// checkpoint that waits for a decision is a gap that is marked.
    pub fn is_gap(&self) -> bool {
        self.measurement().is_none()
    }
}

/// One checkpoint of one day in the trends.
#[derive(Debug, Clone, PartialEq)]
pub struct TrendPoint {
    pub tracking_date: NaiveDate,
    pub checkpoint_id: CheckpointId,
    pub outcome: TrendOutcome,
}

/// The trends of the checkpoints of the subject.
pub struct Trends<S> {
    store: S,
}

impl<S: ReviewStore> Trends<S> {
    pub fn new(store: S) -> Self {
        Self { store }
    }

    /// The outcome of every checkpoint of the range.
    ///
    /// The points cover every day of the range and every checkpoint the operator asked
    /// about, so a day without a reading is a point of its own and the graph can break
    /// its line there.
    pub async fn query(
        &self,
        from: NaiveDate,
        through: NaiveDate,
        checkpoint: Option<CheckpointId>,
    ) -> Result<Vec<TrendPoint>, TrendError> {
        if through < from {
            return Err(TrendError::InvalidRequest(
                "the range ends before it starts".to_string(),
            ));
        }
        if (through - from).num_days() >= MAXIMUM_RANGE_DAYS {
            return Err(TrendError::InvalidRequest(format!(
                "the range covers more than {MAXIMUM_RANGE_DAYS} days"
            )));
        }

        let stored = self
            .store
            .list_checkpoints(from, through)
            .await
            .map_err(TrendError::Storage)?;

        let checkpoints: Vec<CheckpointId> = match checkpoint {
            Some(checkpoint) => vec![checkpoint],
            None => CheckpointId::ALL.to_vec(),
        };

        let mut points = Vec::new();
        let mut day = Some(from);
        while let Some(tracking_date) = day {
            if tracking_date > through {
                break;
            }
            for checkpoint_id in &checkpoints {
                let outcome = match stored.iter().find(|stored| {
                    stored.tracking_date == tracking_date
                        && stored.checkpoint_id == checkpoint_id.code()
                }) {
                    Some(stored) => outcome_of(stored)?,
                    None => TrendOutcome::Missing,
                };
                points.push(TrendPoint {
                    tracking_date,
                    checkpoint_id: *checkpoint_id,
                    outcome,
                });
            }
            day = tracking_date.succ_opt();
        }

        Ok(points)
    }
}

/// The outcome of a stored checkpoint, as the domain derives it.
fn outcome_of(stored: &StoredCheckpoint) -> Result<TrendOutcome, TrendError> {
    let checkpoint = domain_checkpoint(stored).map_err(TrendError::Storage)?;

    Ok(match checkpoint.outcome() {
        CheckpointOutcome::Accepted(accepted) => match accepted.source() {
            AcceptedSource::Device => TrendOutcome::Device {
                measurement: *accepted.measurement(),
            },
            AcceptedSource::Manual => TrendOutcome::Manual {
                measurement: *accepted.measurement(),
            },
        },
        CheckpointOutcome::NeedsReview => TrendOutcome::Unresolved,
        CheckpointOutcome::Discarded => TrendOutcome::Discarded,
        CheckpointOutcome::Missing => TrendOutcome::Missing,
    })
}
