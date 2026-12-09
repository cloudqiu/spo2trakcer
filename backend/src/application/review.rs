//! The review of the checkpoints that need a decision.
//!
//! The operator loads the checkpoints that wait for a review, looks at their candidates
//! and decides. Every decision names the version of the checkpoint it was made against,
//! so a decision that was made against an outdated view is refused instead of
//! overwriting a newer state.

use chrono::{DateTime, NaiveDate, Utc};
use uuid::Uuid;

use spo2_tracker_domain::checkpoint::{CheckpointId, CheckpointKey};
use spo2_tracker_domain::measurement::Measurement;
use spo2_tracker_domain::reconciliation::{
    AcceptedSource, Candidate, Checkpoint, CheckpointOutcome, OutcomeStatus, ReviewDecision,
    ReviewError as DomainReviewError, ReviewSelection, ReviewVersion,
};

use super::ingestion::{measurement_of, MeasurementRequest};
use super::ports::{
    ReviewStore, StorageFailure, StoredCandidate, StoredCheckpoint, StoredDecision,
};

/// The most days a range of tracking dates may cover.
pub const MAXIMUM_RANGE_DAYS: i64 = 366;

/// The prefix of the version token the dashboard sends back.
const VERSION_PREFIX: &str = "review-";

/// Why a review request was refused.
#[derive(Debug)]
pub enum ReviewError {
    /// The request itself is not usable.
    InvalidRequest(String),
    /// The checkpoint is unknown.
    NotFound,
    /// The checkpoint changed after the reviewer loaded it.
    Stale,
    /// The checkpoint does not wait for a decision.
    NotInReview,
    /// The store failed.
    Storage(StorageFailure),
}

impl std::fmt::Display for ReviewError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReviewError::InvalidRequest(detail) => {
                write!(formatter, "the request is not usable: {detail}")
            }
            ReviewError::NotFound => write!(formatter, "the checkpoint is unknown"),
            ReviewError::Stale => write!(
                formatter,
                "the checkpoint changed after the reviewer loaded it"
            ),
            ReviewError::NotInReview => {
                write!(formatter, "the checkpoint does not wait for a decision")
            }
            ReviewError::Storage(failure) => write!(formatter, "{failure}"),
        }
    }
}

impl std::error::Error for ReviewError {}

/// A checkpoint that waits for a decision.
#[derive(Debug, Clone, PartialEq)]
pub struct ConflictSummary {
    pub checkpoint_record_id: Uuid,
    pub tracking_date: NaiveDate,
    pub checkpoint_id: CheckpointId,
    pub candidate_count: usize,
}

/// One candidate of a checkpoint.
#[derive(Debug, Clone, PartialEq)]
pub struct CandidateView {
    pub candidate_id: Uuid,
    pub device_id: Uuid,
    pub device_label: String,
    pub reading_id: Uuid,
    pub revision: u32,
    pub measurement: Measurement,
}

/// The outcome of a checkpoint.
#[derive(Debug, Clone, PartialEq)]
pub struct OutcomeView {
    pub status: OutcomeStatus,
    pub measurement: Option<Measurement>,
    pub source: Option<AcceptedSource>,
}

/// The choice a decision made.
#[derive(Debug, Clone, PartialEq)]
pub enum SelectionView {
    KeepCandidate { candidate_id: Uuid },
    DiscardAll,
    EnterReplacement { measurement: Measurement },
}

/// One decision of the operator.
#[derive(Debug, Clone, PartialEq)]
pub struct DecisionView {
    pub decision_id: Uuid,
    pub decided_at: DateTime<Utc>,
    pub reviewer_label: String,
    pub reviewed_version: String,
    pub selection: SelectionView,
}

/// The state of a checkpoint.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckpointView {
    pub checkpoint_record_id: Uuid,
    pub tracking_date: NaiveDate,
    pub checkpoint_id: CheckpointId,
    pub review_version: String,
    pub candidates: Vec<CandidateView>,
    pub outcome: OutcomeView,
    pub decisions: Vec<DecisionView>,
}

/// The choice the reviewer makes.
#[derive(Debug, Clone, PartialEq)]
pub enum SelectionRequest {
    KeepCandidate { candidate_id: Uuid },
    DiscardAll,
    EnterReplacement { measurement: MeasurementRequest },
}

/// The operator that makes a decision.
#[derive(Debug, Clone, PartialEq)]
pub struct Reviewer {
    /// The stable identity of the operator.
    pub id: String,
    /// The name of the operator, shown with the decision.
    pub label: String,
}

impl Reviewer {
    /// The identity the domain records.
    ///
    /// The identity of an operator is stable across restarts, so the decisions stay
    /// attributable to the same person.
    fn reviewer_id(&self) -> Uuid {
        Uuid::new_v5(&Uuid::NAMESPACE_OID, self.id.as_bytes())
    }
}

/// The review of the checkpoints that need a decision.
pub struct Review<S> {
    store: S,
}

impl<S: ReviewStore> Review<S> {
    pub fn new(store: S) -> Self {
        Self { store }
    }

    /// Lists the checkpoints that wait for a decision.
    pub async fn list_conflicts(
        &self,
        from: NaiveDate,
        through: NaiveDate,
    ) -> Result<Vec<ConflictSummary>, ReviewError> {
        if through < from {
            return Err(ReviewError::InvalidRequest(
                "the range ends before it starts".to_string(),
            ));
        }
        if (through - from).num_days() >= MAXIMUM_RANGE_DAYS {
            return Err(ReviewError::InvalidRequest(format!(
                "the range covers more than {MAXIMUM_RANGE_DAYS} days"
            )));
        }

        let checkpoints = self
            .store
            .list_checkpoints(from, through)
            .await
            .map_err(ReviewError::Storage)?;

        let mut conflicts = Vec::new();
        for stored in checkpoints {
            let checkpoint = checkpoint_of(&stored)?;
            if checkpoint.outcome().status() != OutcomeStatus::NeedsReview {
                continue;
            }
            conflicts.push(ConflictSummary {
                checkpoint_record_id: parse_uuid(&stored.checkpoint_record_id)?,
                tracking_date: stored.tracking_date,
                checkpoint_id: parse_checkpoint(&stored.checkpoint_id)?,
                candidate_count: stored.candidates.len(),
            });
        }

        conflicts.sort_by(|left, right| {
            left.tracking_date.cmp(&right.tracking_date).then_with(|| {
                checkpoint_order(left.checkpoint_id).cmp(&checkpoint_order(right.checkpoint_id))
            })
        });

        Ok(conflicts)
    }

    /// Loads the state of a checkpoint.
    pub async fn load_checkpoint(
        &self,
        checkpoint_record_id: Uuid,
    ) -> Result<CheckpointView, ReviewError> {
        let stored = self
            .store
            .load_checkpoint(checkpoint_record_id.to_string())
            .await
            .map_err(ReviewError::Storage)?;

        let Some(stored) = stored else {
            return Err(ReviewError::NotFound);
        };

        checkpoint_view(stored)
    }

    /// Records the decision of the operator.
    ///
    /// The decision names the version the reviewer loaded, and the store only writes it
    /// while that version still holds. A decision that lost the race is refused, so the
    /// reviewer has to load the checkpoint again.
    pub async fn decide(
        &self,
        checkpoint_record_id: Uuid,
        expected_version: u64,
        selection: SelectionRequest,
        reviewer: Reviewer,
        now: DateTime<Utc>,
    ) -> Result<CheckpointView, ReviewError> {
        let stored = self
            .store
            .load_checkpoint(checkpoint_record_id.to_string())
            .await
            .map_err(ReviewError::Storage)?;

        let Some(stored) = stored else {
            return Err(ReviewError::NotFound);
        };

        let mut checkpoint = checkpoint_of(&stored)?;
        let selection = selection_of(&checkpoint, selection)?;

        let decision = checkpoint
            .review(
                Uuid::new_v4(),
                ReviewVersion::new(expected_version),
                selection,
                reviewer.reviewer_id(),
                now,
            )
            .map_err(review_failure)?;

        let stored_decision = StoredDecision {
            id: decision.decision_id().to_string(),
            checkpoint_record_id: checkpoint_record_id.to_string(),
            reviewer_id: reviewer.id.clone(),
            reviewer_label: reviewer.label.clone(),
            action: action_of(decision.selection()).to_string(),
            candidate_reading_id: match decision.selection() {
                ReviewSelection::KeepCandidate { reading_id, .. } => Some(reading_id.to_string()),
                _ => None,
            },
            measurement: match decision.selection() {
                ReviewSelection::KeepCandidate { measurement, .. } => Some(*measurement),
                ReviewSelection::EnterReplacement { measurement } => Some(*measurement),
                ReviewSelection::DiscardAll => None,
            },
            reviewed_version: decision.reviewed_version().value(),
            decided_at: decision.decided_at(),
        };

        let written = self
            .store
            .save_decision(stored_decision, expected_version)
            .await
            .map_err(ReviewError::Storage)?;
        if !written {
            return Err(ReviewError::Stale);
        }

        self.load_checkpoint(checkpoint_record_id).await
    }
}

/// The token the dashboard sends the review version back as.
pub fn version_token(value: u64) -> String {
    format!("{VERSION_PREFIX}{value}")
}

/// Reads the review version out of the token of the dashboard.
pub fn parse_version_token(token: &str) -> Option<u64> {
    let value = token.strip_prefix(VERSION_PREFIX)?;
    value.parse::<u64>().ok().filter(|value| *value > 0)
}

/// The identity of a candidate.
///
/// The identity stays the same for every load, so the reviewer can name the candidate it
/// looked at.
pub fn candidate_id(device_id: &Uuid, reading_id: &Uuid) -> Uuid {
    let name = format!("spo2tracker-candidate:{device_id}:{reading_id}");
    Uuid::new_v5(&Uuid::NAMESPACE_OID, name.as_bytes())
}

/// The place of a checkpoint in the order of a tracking day.
fn checkpoint_order(checkpoint_id: CheckpointId) -> usize {
    CheckpointId::ALL
        .iter()
        .position(|id| *id == checkpoint_id)
        .unwrap_or(usize::MAX)
}

/// Reads a stored identifier.
fn parse_uuid(value: &str) -> Result<Uuid, ReviewError> {
    Uuid::parse_str(value).map_err(|error| {
        ReviewError::Storage(StorageFailure::new(format!(
            "the stored identifier is not an id: {error}"
        )))
    })
}

/// Reads a stored checkpoint.
fn parse_checkpoint(value: &str) -> Result<CheckpointId, ReviewError> {
    CheckpointId::from_code(value).ok_or_else(|| {
        ReviewError::Storage(StorageFailure::new(
            "the stored checkpoint is not a known slot".to_string(),
        ))
    })
}

/// The domain checkpoint of the stored facts.
fn checkpoint_of(stored: &StoredCheckpoint) -> Result<Checkpoint, ReviewError> {
    let subject_id = parse_uuid(&stored.subject_id)?;
    let checkpoint_id = parse_checkpoint(&stored.checkpoint_id)?;
    let key = CheckpointKey::new(subject_id, stored.tracking_date, checkpoint_id);

    let decided_at = stored.decisions.last().map(|decision| decision.decided_at);

    let mut candidates = Vec::with_capacity(stored.candidates.len());
    let mut later = Vec::new();
    for candidate in &stored.candidates {
        let domain_candidate = candidate_of(candidate)?;
        if let Some(decided_at) = decided_at {
            if candidate.recorded_at > decided_at {
                later.push(domain_candidate.clone());
            }
        }
        candidates.push(domain_candidate);
    }

    let mut decisions = Vec::with_capacity(stored.decisions.len());
    for decision in &stored.decisions {
        decisions.push(decision_of(decision, &stored.candidates)?);
    }

    Ok(Checkpoint::restored(
        key,
        ReviewVersion::new(stored.review_version),
        candidates,
        later,
        decisions,
        stored.discarded.clone(),
    ))
}

/// The domain candidate of a stored one.
fn candidate_of(stored: &StoredCandidate) -> Result<Candidate, ReviewError> {
    Candidate::new(
        parse_uuid(&stored.reading_id)?,
        parse_uuid(&stored.device_id)?,
        stored.revision,
        stored.measurement,
    )
    .map_err(|error| {
        ReviewError::Storage(StorageFailure::new(format!(
            "the stored candidate is not usable: {error}"
        )))
    })
}

/// The domain decision of a stored one.
fn decision_of(
    stored: &StoredDecision,
    candidates: &[StoredCandidate],
) -> Result<ReviewDecision, ReviewError> {
    let selection = match stored.action.as_str() {
        "keep_candidate" => {
            let reading_id = stored
                .candidate_reading_id
                .as_deref()
                .ok_or_else(|| {
                    ReviewError::Storage(StorageFailure::new(
                        "the kept decision lost its reading".to_string(),
                    ))
                })
                .and_then(parse_uuid)?;
            let measurement = match stored.measurement {
                Some(measurement) => measurement,
                None => candidates
                    .iter()
                    .find(|candidate| parse_uuid(&candidate.reading_id).ok() == Some(reading_id))
                    .map(|candidate| candidate.measurement)
                    .ok_or_else(|| {
                        ReviewError::Storage(StorageFailure::new(
                            "the kept decision lost its measurement".to_string(),
                        ))
                    })?,
            };
            ReviewSelection::KeepCandidate {
                reading_id,
                measurement,
            }
        }
        "discard_all" => ReviewSelection::DiscardAll,
        "enter_replacement" => {
            let measurement = stored.measurement.ok_or_else(|| {
                ReviewError::Storage(StorageFailure::new(
                    "the replacement decision lost its measurement".to_string(),
                ))
            })?;
            ReviewSelection::EnterReplacement { measurement }
        }
        action => {
            return Err(ReviewError::Storage(StorageFailure::new(format!(
                "the stored decision has an unknown action: {action}"
            ))))
        }
    };

    Ok(ReviewDecision::new(
        parse_uuid(&stored.id)?,
        stored.decided_at,
        reviewer_id_of(&stored.reviewer_id),
        ReviewVersion::new(stored.reviewed_version),
        selection,
    ))
}

/// The domain selection of the request.
fn selection_of(
    checkpoint: &Checkpoint,
    request: SelectionRequest,
) -> Result<ReviewSelection, ReviewError> {
    match request {
        SelectionRequest::KeepCandidate { candidate_id } => {
            let candidate = checkpoint
                .candidates()
                .iter()
                .find(|candidate| candidate_id_of(candidate) == candidate_id)
                .ok_or_else(|| {
                    ReviewError::InvalidRequest(
                        "the candidate is not part of the checkpoint".to_string(),
                    )
                })?;
            Ok(ReviewSelection::KeepCandidate {
                reading_id: candidate.reading_id(),
                measurement: *candidate.measurement(),
            })
        }
        SelectionRequest::DiscardAll => Ok(ReviewSelection::DiscardAll),
        SelectionRequest::EnterReplacement { measurement } => {
            let measurement = measurement_of(&measurement)
                .map_err(|error| ReviewError::InvalidRequest(error.reason))?;
            Ok(ReviewSelection::EnterReplacement { measurement })
        }
    }
}

/// The identity of the operator that made a stored decision.
///
/// The operator keeps a stable identity, so the decisions stay attributable to the same
/// person across restarts.
fn reviewer_id_of(operator_id: &str) -> Uuid {
    Uuid::new_v5(&Uuid::NAMESPACE_OID, operator_id.as_bytes())
}

/// The identity of a candidate of the domain.
fn candidate_id_of(candidate: &Candidate) -> Uuid {
    candidate_id(&candidate.device_id(), &candidate.reading_id())
}

/// The action of a selection, as the database keeps it.
fn action_of(selection: &ReviewSelection) -> &'static str {
    match selection {
        ReviewSelection::KeepCandidate { .. } => "keep_candidate",
        ReviewSelection::DiscardAll => "discard_all",
        ReviewSelection::EnterReplacement { .. } => "enter_replacement",
    }
}

/// The refusal of the domain.
fn review_failure(error: DomainReviewError) -> ReviewError {
    match error {
        DomainReviewError::StaleReview { .. } => ReviewError::Stale,
        DomainReviewError::NotInReview => ReviewError::NotInReview,
        DomainReviewError::UnknownCandidate { .. } => {
            ReviewError::InvalidRequest("the candidate is not part of the checkpoint".to_string())
        }
    }
}

/// The state of a checkpoint for the dashboard.
fn checkpoint_view(stored: StoredCheckpoint) -> Result<CheckpointView, ReviewError> {
    let checkpoint = checkpoint_of(&stored)?;

    let candidates: Vec<CandidateView> = stored
        .candidates
        .iter()
        .map(|candidate| {
            Ok(CandidateView {
                candidate_id: candidate_id(
                    &parse_uuid(&candidate.device_id)?,
                    &parse_uuid(&candidate.reading_id)?,
                ),
                device_id: parse_uuid(&candidate.device_id)?,
                device_label: candidate.device_label.clone(),
                reading_id: parse_uuid(&candidate.reading_id)?,
                revision: candidate.revision,
                measurement: candidate.measurement,
            })
        })
        .collect::<Result<Vec<CandidateView>, ReviewError>>()?;

    let decisions: Vec<DecisionView> = stored
        .decisions
        .iter()
        .map(|decision| {
            Ok(DecisionView {
                decision_id: parse_uuid(&decision.id)?,
                decided_at: decision.decided_at,
                reviewer_label: decision.reviewer_label.clone(),
                reviewed_version: version_token(decision.reviewed_version),
                selection: selection_view(decision, &candidates)?,
            })
        })
        .collect::<Result<Vec<DecisionView>, ReviewError>>()?;

    let outcome = outcome_of(&checkpoint);

    Ok(CheckpointView {
        checkpoint_record_id: parse_uuid(&stored.checkpoint_record_id)?,
        tracking_date: stored.tracking_date,
        checkpoint_id: parse_checkpoint(&stored.checkpoint_id)?,
        review_version: version_token(stored.review_version),
        candidates,
        outcome,
        decisions,
    })
}

/// The outcome of a checkpoint, with the accepted reading when there is one.
fn outcome_of(checkpoint: &Checkpoint) -> OutcomeView {
    let outcome = checkpoint.outcome();

    let (measurement, source) = match outcome {
        CheckpointOutcome::Accepted(accepted) => {
            (Some(*accepted.measurement()), Some(accepted.source()))
        }
        _ => (None, None),
    };

    OutcomeView {
        status: outcome.status(),
        measurement,
        source,
    }
}

/// The choice of a decision, in the vocabulary of the dashboard.
fn selection_view(
    decision: &StoredDecision,
    candidates: &[CandidateView],
) -> Result<SelectionView, ReviewError> {
    match decision.action.as_str() {
        "keep_candidate" => {
            let reading_id = decision
                .candidate_reading_id
                .as_deref()
                .ok_or_else(|| {
                    ReviewError::Storage(StorageFailure::new(
                        "the kept decision lost its reading".to_string(),
                    ))
                })
                .and_then(parse_uuid)?;
            let candidate = candidates
                .iter()
                .find(|candidate| candidate.reading_id == reading_id)
                .ok_or_else(|| {
                    ReviewError::Storage(StorageFailure::new(
                        "the kept decision lost its candidate".to_string(),
                    ))
                })?;
            Ok(SelectionView::KeepCandidate {
                candidate_id: candidate.candidate_id,
            })
        }
        "discard_all" => Ok(SelectionView::DiscardAll),
        "enter_replacement" => {
            let measurement = decision.measurement.ok_or_else(|| {
                ReviewError::Storage(StorageFailure::new(
                    "the replacement decision lost its measurement".to_string(),
                ))
            })?;
            Ok(SelectionView::EnterReplacement { measurement })
        }
        action => Err(ReviewError::Storage(StorageFailure::new(format!(
            "the stored decision has an unknown action: {action}"
        )))),
    }
}
