//! The checkpoint facts the store holds and the state they lead to.
//!
//! Both the ingestion and the review read the checkpoint, so both answer with the same
//! state. The rules that turn the facts into an outcome live in the domain, and the
//! application only assembles them.

use uuid::Uuid;

use spo2_tracker_domain::checkpoint::{CheckpointId, CheckpointKey};
use spo2_tracker_domain::reconciliation::{
    Candidate, Checkpoint, OutcomeStatus, ReviewDecision, ReviewSelection, ReviewVersion,
};

use super::ports::{StorageFailure, StoredCandidate, StoredCheckpoint, StoredDecision};

/// The domain checkpoint of the stored facts.
///
/// The candidates are the newest revision of every reading of the checkpoint, the
/// decisions are the history of the operator, the discarded values are the candidates
/// that were discarded, and the later candidates are the ones that arrived after the last
/// decision.
pub fn domain_checkpoint(stored: &StoredCheckpoint) -> Result<Checkpoint, StorageFailure> {
    let subject_id = parse_uuid(&stored.subject_id)?;
    let checkpoint_id = parse_checkpoint(&stored.checkpoint_id)?;
    let key = CheckpointKey::new(subject_id, stored.tracking_date, checkpoint_id);

    let mut candidates = Vec::with_capacity(stored.candidates.len());
    for candidate in &stored.candidates {
        candidates.push(candidate_of(candidate)?);
    }
    let later = later_candidates(stored)?;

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

/// The candidates that arrived after the last decision.
///
/// A revision that was recorded at or after the moment of the last decision came after
/// the reviewer looked at the checkpoint, so it can reopen the review.
pub fn later_candidates(stored: &StoredCheckpoint) -> Result<Vec<Candidate>, StorageFailure> {
    let Some(decided_at) = stored.decisions.last().map(|decision| decision.decided_at) else {
        return Ok(Vec::new());
    };

    let mut later = Vec::new();
    for candidate in &stored.candidates {
        if candidate.recorded_at >= decided_at {
            later.push(candidate_of(candidate)?);
        }
    }
    Ok(later)
}

/// The outcome of a stored checkpoint, as the domain derives it.
pub fn outcome_status(stored: &StoredCheckpoint) -> Result<OutcomeStatus, StorageFailure> {
    Ok(domain_checkpoint(stored)?.outcome().status())
}

/// Reads a stored identifier.
pub fn parse_uuid(value: &str) -> Result<Uuid, StorageFailure> {
    Uuid::parse_str(value).map_err(|error| {
        StorageFailure::new(format!("the stored identifier is not an id: {error}"))
    })
}

/// Reads a stored checkpoint.
pub fn parse_checkpoint(value: &str) -> Result<CheckpointId, StorageFailure> {
    CheckpointId::from_code(value)
        .ok_or_else(|| StorageFailure::new("the stored checkpoint is not a known slot".to_string()))
}

/// The domain candidate of a stored one.
fn candidate_of(stored: &StoredCandidate) -> Result<Candidate, StorageFailure> {
    Candidate::new(
        parse_uuid(&stored.reading_id)?,
        parse_uuid(&stored.device_id)?,
        stored.revision,
        stored.measurement,
    )
    .map_err(|error| StorageFailure::new(format!("the stored candidate is not usable: {error}")))
}

/// The domain decision of a stored one.
fn decision_of(
    stored: &StoredDecision,
    candidates: &[StoredCandidate],
) -> Result<ReviewDecision, StorageFailure> {
    let selection = match stored.action.as_str() {
        "keep_candidate" => {
            let reading_id = stored
                .candidate_reading_id
                .as_deref()
                .ok_or_else(|| {
                    StorageFailure::new("the kept decision lost its reading".to_string())
                })
                .and_then(parse_uuid)?;
            let measurement = match stored.measurement {
                Some(measurement) => measurement,
                None => candidates
                    .iter()
                    .find(|candidate| parse_uuid(&candidate.reading_id).ok() == Some(reading_id))
                    .map(|candidate| candidate.measurement)
                    .ok_or_else(|| {
                        StorageFailure::new("the kept decision lost its measurement".to_string())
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
                StorageFailure::new("the replacement decision lost its measurement".to_string())
            })?;
            ReviewSelection::EnterReplacement { measurement }
        }
        action => {
            return Err(StorageFailure::new(format!(
                "the stored decision has an unknown action: {action}"
            )))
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

/// The identity of the operator that made a stored decision.
///
/// The operator keeps a stable identity, so the decisions stay attributable to the same
/// person across restarts.
fn reviewer_id_of(operator_id: &str) -> Uuid {
    Uuid::new_v5(&Uuid::NAMESPACE_OID, operator_id.as_bytes())
}
