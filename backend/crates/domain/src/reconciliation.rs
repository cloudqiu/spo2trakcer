//! Reconciliation of the candidates that can represent one checkpoint.
//!
//! The backend never chooses between competing candidates by itself. It accepts a reading
//! when every candidate agrees, asks for review when the candidates differ, and keeps the
//! operator's decision beside the submitted revisions.

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::checkpoint::CheckpointKey;
use crate::measurement::{Measurement, ReadingField};

/// Identifies the exact state a reviewer looked at.
///
/// The version changes whenever the candidates or the resolution change, so a decision made
/// against an outdated view is refused instead of overwriting a newer state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReviewVersion(u64);

impl ReviewVersion {
    pub fn initial() -> Self {
        Self(1)
    }

    /// The version a stored checkpoint carries.
    pub fn new(value: u64) -> Self {
        Self(value.max(1))
    }

    pub fn value(self) -> u64 {
        self.0
    }

    fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

/// One device's current revision for a reading that can represent the checkpoint.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    reading_id: Uuid,
    device_id: Uuid,
    revision: u32,
    measurement: Measurement,
}

impl Candidate {
    pub fn new(
        reading_id: Uuid,
        device_id: Uuid,
        revision: u32,
        measurement: Measurement,
    ) -> Result<Self, CandidateError> {
        if revision == 0 {
            return Err(CandidateError::NonPositiveRevision);
        }
        Ok(Self {
            reading_id,
            device_id,
            revision,
            measurement,
        })
    }

    pub fn reading_id(&self) -> Uuid {
        self.reading_id
    }

    pub fn device_id(&self) -> Uuid {
        self.device_id
    }

    pub fn revision(&self) -> u32 {
        self.revision
    }

    pub fn measurement(&self) -> &Measurement {
        &self.measurement
    }
}

/// Why a candidate was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateError {
    NonPositiveRevision,
}

impl std::fmt::Display for CandidateError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CandidateError::NonPositiveRevision => {
                write!(formatter, "the revision number must be positive")
            }
        }
    }
}

impl std::error::Error for CandidateError {}

/// What the operator chose for the checkpoint.
///
/// A decision keeps the values it acted on, so the history of a review stays readable
/// even when the candidate it named changes later.
#[derive(Debug, Clone, PartialEq)]
pub enum ReviewSelection {
    KeepCandidate {
        reading_id: Uuid,
        measurement: Measurement,
    },
    DiscardAll,
    EnterReplacement {
        measurement: Measurement,
    },
}

/// An operator decision. Decisions are immutable and stay in the checkpoint's history.
#[derive(Debug, Clone, PartialEq)]
pub struct ReviewDecision {
    decision_id: Uuid,
    decided_at: DateTime<Utc>,
    reviewer: Uuid,
    reviewed_version: ReviewVersion,
    selection: ReviewSelection,
}

impl ReviewDecision {
    /// Builds a decision out of the facts the database holds.
    pub fn new(
        decision_id: Uuid,
        decided_at: DateTime<Utc>,
        reviewer: Uuid,
        reviewed_version: ReviewVersion,
        selection: ReviewSelection,
    ) -> Self {
        Self {
            decision_id,
            decided_at,
            reviewer,
            reviewed_version,
            selection,
        }
    }

    pub fn decision_id(&self) -> Uuid {
        self.decision_id
    }

    pub fn decided_at(&self) -> DateTime<Utc> {
        self.decided_at
    }

    pub fn reviewer(&self) -> Uuid {
        self.reviewer
    }

    pub fn reviewed_version(&self) -> ReviewVersion {
        self.reviewed_version
    }

    pub fn selection(&self) -> &ReviewSelection {
        &self.selection
    }
}

/// Where an accepted reading came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcceptedSource {
    Device,
    Manual,
}

/// The accepted reading for a checkpoint.
#[derive(Debug, Clone, PartialEq)]
pub struct AcceptedReading {
    measurement: Measurement,
    source: AcceptedSource,
    reading_id: Option<Uuid>,
}

impl AcceptedReading {
    pub fn measurement(&self) -> &Measurement {
        &self.measurement
    }

    pub fn source(&self) -> AcceptedSource {
        self.source
    }

    /// The kept candidate, when a device reading was accepted.
    pub fn reading_id(&self) -> Option<Uuid> {
        self.reading_id
    }
}

/// The state of a checkpoint's outcome.
#[derive(Debug, Clone, PartialEq)]
pub enum CheckpointOutcome {
    Missing,
    Accepted(AcceptedReading),
    NeedsReview,
    Discarded,
}

impl CheckpointOutcome {
    pub fn status(&self) -> OutcomeStatus {
        match self {
            CheckpointOutcome::Missing => OutcomeStatus::Missing,
            CheckpointOutcome::Accepted(_) => OutcomeStatus::Accepted,
            CheckpointOutcome::NeedsReview => OutcomeStatus::NeedsReview,
            CheckpointOutcome::Discarded => OutcomeStatus::Discarded,
        }
    }

    /// The accepted measurement, which trends plot and gaps report.
    pub fn accepted_measurement(&self) -> Option<&Measurement> {
        match self {
            CheckpointOutcome::Accepted(accepted) => Some(accepted.measurement()),
            _ => None,
        }
    }
}

/// The vocabulary of a checkpoint's outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutcomeStatus {
    Missing,
    Accepted,
    NeedsReview,
    Discarded,
}

impl OutcomeStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            OutcomeStatus::Missing => "missing",
            OutcomeStatus::Accepted => "accepted",
            OutcomeStatus::NeedsReview => "needs_review",
            OutcomeStatus::Discarded => "discarded",
        }
    }
}

/// What a submission did to the checkpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmissionOutcome {
    Recorded,
    Ignored(IgnoredReason),
}

/// Why a submission changed nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoredReason {
    /// The reading already has this revision or a newer one.
    OutdatedRevision { current_revision: u32 },
}

/// One checkpoint of the subject on one tracking day, with its candidates and decisions.
#[derive(Debug, Clone, PartialEq)]
pub struct Checkpoint {
    key: CheckpointKey,
    candidates: Vec<Candidate>,
    outcome: CheckpointOutcome,
    decisions: Vec<ReviewDecision>,
    discarded: Vec<Measurement>,
    version: ReviewVersion,
}

impl Checkpoint {
    pub fn new(key: CheckpointKey) -> Self {
        Self {
            key,
            candidates: Vec::new(),
            outcome: CheckpointOutcome::Missing,
            decisions: Vec::new(),
            discarded: Vec::new(),
            version: ReviewVersion::initial(),
        }
    }

    pub fn key(&self) -> &CheckpointKey {
        &self.key
    }

    pub fn candidates(&self) -> &[Candidate] {
        &self.candidates
    }

    pub fn outcome(&self) -> &CheckpointOutcome {
        &self.outcome
    }

    /// The operator's decisions, oldest first.
    pub fn decisions(&self) -> &[ReviewDecision] {
        &self.decisions
    }

    pub fn version(&self) -> ReviewVersion {
        self.version
    }

    /// The fields the candidates of the checkpoint disagree on.
    ///
    /// A field is a disagreement when the candidates do not all hold the same value
    /// for it. Those fields are the ones the operator has to look at to tell the
    /// versions apart, so the pages mark them.
    pub fn disagreements(&self) -> Vec<ReadingField> {
        let Some(first) = self.candidates.first() else {
            return Vec::new();
        };

        ReadingField::ALL
            .into_iter()
            .filter(|field| {
                self.candidates.iter().any(|candidate| {
                    candidate
                        .measurement()
                        .differs_in(*field, first.measurement())
                })
            })
            .collect()
    }

    /// The fields where the given candidate holds a value that fewer than half of the
    /// candidates share.
    ///
    /// With two versions neither of them is in the minority, so the operator compares
    /// them by hand. With three versions the one that stands out is marked.
    pub fn minority_fields(&self, candidate: &Candidate) -> Vec<ReadingField> {
        let total = self.candidates.len();
        if total == 0 {
            return Vec::new();
        }

        ReadingField::ALL
            .into_iter()
            .filter(|field| {
                let alike = self
                    .candidates
                    .iter()
                    .filter(|other| {
                        !candidate
                            .measurement()
                            .differs_in(*field, other.measurement())
                    })
                    .count();
                alike * 2 < total
            })
            .collect()
    }

    /// Records a submitted candidate.
    ///
    /// A candidate whose revision is not newer than the one already recorded changes nothing.
    /// A candidate that agrees with the current outcome keeps it, and a candidate that differs
    /// reopens the checkpoint for review.
    pub fn submit(&mut self, candidate: Candidate) -> SubmissionOutcome {
        if let Some(current) = self
            .candidates
            .iter()
            .find(|existing| existing.reading_id() == candidate.reading_id())
        {
            if candidate.revision() <= current.revision() {
                return SubmissionOutcome::Ignored(IgnoredReason::OutdatedRevision {
                    current_revision: current.revision(),
                });
            }
        }

        let measurement = *candidate.measurement();
        match self
            .candidates
            .iter()
            .position(|existing| existing.reading_id() == candidate.reading_id())
        {
            Some(index) => self.candidates[index] = candidate,
            None => self.candidates.push(candidate),
        }
        self.version = self.version.next();

        match self.outcome.clone() {
            CheckpointOutcome::Missing | CheckpointOutcome::NeedsReview => {
                self.outcome = self.resolve_from_candidates();
            }
            CheckpointOutcome::Accepted(accepted) => {
                if !measurement.same_reading_as(accepted.measurement()) {
                    self.outcome = CheckpointOutcome::NeedsReview;
                }
            }
            CheckpointOutcome::Discarded => {
                let still_discarded = self
                    .discarded
                    .iter()
                    .any(|value| value.same_reading_as(&measurement));
                if !still_discarded {
                    self.outcome = CheckpointOutcome::NeedsReview;
                }
            }
        }

        SubmissionOutcome::Recorded
    }

    /// Applies an operator's decision to the snapshot the reviewer saw.
    ///
    /// The decision must name the version the reviewer loaded. A submission that changed the
    /// candidates in the meantime makes the decision stale, and the reviewer has to reload
    /// the checkpoint before deciding again.
    pub fn review(
        &mut self,
        decision_id: Uuid,
        expected_version: ReviewVersion,
        selection: ReviewSelection,
        reviewer: Uuid,
        decided_at: DateTime<Utc>,
    ) -> Result<ReviewDecision, ReviewError> {
        if expected_version != self.version {
            return Err(ReviewError::StaleReview {
                expected: expected_version,
                current: self.version,
            });
        }
        if self.outcome.status() != OutcomeStatus::NeedsReview {
            return Err(ReviewError::NotInReview);
        }

        match &selection {
            ReviewSelection::KeepCandidate {
                reading_id,
                measurement,
            } => {
                // The candidate has to be part of the checkpoint, and the values the
                // operator acted on become the accepted reading.
                if !self
                    .candidates
                    .iter()
                    .any(|candidate| candidate.reading_id() == *reading_id)
                {
                    return Err(ReviewError::UnknownCandidate {
                        reading_id: *reading_id,
                    });
                }
                self.outcome = CheckpointOutcome::Accepted(AcceptedReading {
                    measurement: *measurement,
                    source: AcceptedSource::Device,
                    reading_id: Some(*reading_id),
                });
            }
            ReviewSelection::DiscardAll => {
                self.discarded = self
                    .candidates
                    .iter()
                    .map(|candidate| *candidate.measurement())
                    .collect();
                self.outcome = CheckpointOutcome::Discarded;
            }
            ReviewSelection::EnterReplacement { measurement } => {
                self.outcome = CheckpointOutcome::Accepted(AcceptedReading {
                    measurement: *measurement,
                    source: AcceptedSource::Manual,
                    reading_id: None,
                });
            }
        }

        let decision = ReviewDecision {
            decision_id,
            decided_at,
            reviewer,
            reviewed_version: expected_version,
            selection,
        };
        self.decisions.push(decision.clone());
        self.version = self.version.next();
        Ok(decision)
    }

    fn resolve_from_candidates(&self) -> CheckpointOutcome {
        Self::outcome_of_candidates(&self.candidates)
    }

    /// Rebuilds a checkpoint from the facts the database holds.
    ///
    /// The candidates are the newest revision of every reading of the checkpoint, the
    /// decisions are the history of the operator, the discarded values are the candidates
    /// that were discarded, and the later candidates are the ones that arrived after the
    /// last decision. The outcome follows from them: the last decision decides the base
    /// state, and a later candidate that differs from it reopens the review.
    pub fn restored(
        key: CheckpointKey,
        version: ReviewVersion,
        candidates: Vec<Candidate>,
        later: Vec<Candidate>,
        decisions: Vec<ReviewDecision>,
        discarded: Vec<Measurement>,
    ) -> Self {
        let outcome = restored_outcome(&candidates, &later, &decisions, &discarded);
        Self {
            key,
            candidates,
            outcome,
            decisions,
            discarded,
            version,
        }
    }

    /// The outcome of a checkpoint that only has candidates.
    ///
    /// Candidates that agree on their values and their instant share one accepted
    /// reading, and candidates that differ need a review. The operator's decisions are not
    /// part of this: a checkpoint that was decided is rebuilt with `restored`, which
    /// takes the decisions into account.
    pub fn outcome_of_candidates(candidates: &[Candidate]) -> CheckpointOutcome {
        let Some(first) = candidates.first() else {
            return CheckpointOutcome::Missing;
        };
        let agrees = candidates
            .iter()
            .all(|candidate| candidate.measurement().same_reading_as(first.measurement()));
        if agrees {
            CheckpointOutcome::Accepted(AcceptedReading {
                measurement: *first.measurement(),
                source: AcceptedSource::Device,
                reading_id: Some(first.reading_id()),
            })
        } else {
            CheckpointOutcome::NeedsReview
        }
    }
}

/// The outcome a restored checkpoint starts from.
///
/// A checkpoint without decisions takes the outcome of its candidates. A kept candidate
/// and an entered replacement are the accepted state, and a discard is a gap. Candidates
/// that differ from that state reopen the review.
fn restored_outcome(
    candidates: &[Candidate],
    later: &[Candidate],
    decisions: &[ReviewDecision],
    discarded: &[Measurement],
) -> CheckpointOutcome {
    let Some(decision) = decisions.last() else {
        return Checkpoint::outcome_of_candidates(candidates);
    };

    let base = match decision.selection() {
        ReviewSelection::KeepCandidate {
            reading_id,
            measurement,
        } => {
            if candidates
                .iter()
                .any(|candidate| candidate.reading_id() == *reading_id)
            {
                CheckpointOutcome::Accepted(AcceptedReading {
                    measurement: *measurement,
                    source: AcceptedSource::Device,
                    reading_id: Some(*reading_id),
                })
            } else {
                CheckpointOutcome::NeedsReview
            }
        }
        ReviewSelection::DiscardAll => CheckpointOutcome::Discarded,
        ReviewSelection::EnterReplacement { measurement } => {
            CheckpointOutcome::Accepted(AcceptedReading {
                measurement: *measurement,
                source: AcceptedSource::Manual,
                reading_id: None,
            })
        }
    };

    match &base {
        CheckpointOutcome::Accepted(accepted) => {
            if later.iter().any(|candidate| {
                !candidate
                    .measurement()
                    .same_reading_as(accepted.measurement())
            }) {
                CheckpointOutcome::NeedsReview
            } else {
                base
            }
        }
        CheckpointOutcome::Discarded => {
            if later.iter().any(|candidate| {
                !discarded
                    .iter()
                    .any(|value| value.same_reading_as(candidate.measurement()))
            }) {
                CheckpointOutcome::NeedsReview
            } else {
                base
            }
        }
        _ => base,
    }
}

/// Why a decision was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewError {
    /// Another submission changed the snapshot after the reviewer loaded it.
    StaleReview {
        expected: ReviewVersion,
        current: ReviewVersion,
    },
    /// The checkpoint has no competing candidates left to decide.
    NotInReview,
    UnknownCandidate {
        reading_id: Uuid,
    },
}

impl std::fmt::Display for ReviewError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReviewError::StaleReview { expected, current } => write!(
                formatter,
                "the checkpoint changed from version {} to version {}",
                expected.value(),
                current.value()
            ),
            ReviewError::NotInReview => {
                write!(formatter, "the checkpoint is not awaiting review")
            }
            ReviewError::UnknownCandidate { reading_id } => {
                write!(
                    formatter,
                    "the candidate {reading_id} is not part of the checkpoint"
                )
            }
        }
    }
}

impl std::error::Error for ReviewError {}
