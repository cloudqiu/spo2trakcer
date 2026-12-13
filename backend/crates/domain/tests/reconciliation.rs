//! The reconciliation rules for one checkpoint.
//!
//! These cases follow the domain contract: a sole candidate is accepted, competing
//! candidates need review, an outdated revision changes nothing, the operator's three
//! choices are recorded, and a later divergent submission reopens the review.

use chrono::{NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use uuid::Uuid;

use spo2_tracker_domain::checkpoint::{CheckpointId, CheckpointKey};
use spo2_tracker_domain::measurement::{HeartRate, Measurement, ReadingField, SpO2};
use spo2_tracker_domain::reconciliation::{
    AcceptedSource, Candidate, Checkpoint, CheckpointOutcome, IgnoredReason, OutcomeStatus,
    ReviewDecision, ReviewError, ReviewSelection, ReviewVersion, SubmissionOutcome,
};

const REVIEWER: Uuid = Uuid::from_u128(0x9000_0000_0000_4000_8000_0000_0000_0001);

fn key() -> CheckpointKey {
    CheckpointKey::new(
        Uuid::from_u128(0x4000_0000_0000_4000_8000_0000_0000_0001),
        NaiveDate::from_ymd_opt(2026, 12, 6).expect("a valid date"),
        CheckpointId::Movement,
    )
}

fn measurement(spo2: f64, heart_rate: u16, minute: u32) -> Measurement {
    Measurement::new(
        SpO2::new(spo2).expect("a valid percentage"),
        HeartRate::new(heart_rate).expect("a valid heart rate"),
        Utc.with_ymd_and_hms(2026, 12, 6, 8, minute, 0).unwrap(),
        Tz::Asia__Shanghai,
        480,
    )
    .expect("a valid measurement")
}

fn candidate(reading: u128, device: u128, revision: u32, measurement: Measurement) -> Candidate {
    Candidate::new(
        Uuid::from_u128(reading),
        Uuid::from_u128(device),
        revision,
        measurement,
    )
    .expect("a valid candidate")
}

fn decided_at() -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 6, 9, 0, 0).unwrap()
}

#[test]
fn a_single_candidate_is_accepted() {
    let mut checkpoint = Checkpoint::new(key());

    let outcome = checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    ));

    assert_eq!(outcome, SubmissionOutcome::Recorded);
    assert_eq!(checkpoint.outcome().status(), OutcomeStatus::Accepted);
    let accepted = match checkpoint.outcome() {
        CheckpointOutcome::Accepted(accepted) => accepted,
        other => panic!("expected an accepted outcome, got {other:?}"),
    };
    assert_eq!(accepted.source(), AcceptedSource::Device);
    assert_eq!(accepted.measurement().spo2().percent(), 97.0);
    assert_eq!(checkpoint.candidates().len(), 1);
}

#[test]
fn competing_candidates_need_review() {
    let mut checkpoint = Checkpoint::new(key());
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    ));
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0002,
        0x2000_0000_0000_4000_8000_0000_0000_0002,
        1,
        measurement(98.0, 84, 35),
    ));

    assert_eq!(checkpoint.outcome().status(), OutcomeStatus::NeedsReview);
    assert_eq!(checkpoint.candidates().len(), 2);
}

#[test]
fn equivalent_candidates_share_one_outcome_and_keep_both_records() {
    let mut checkpoint = Checkpoint::new(key());
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    ));
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0002,
        0x2000_0000_0000_4000_8000_0000_0000_0002,
        1,
        measurement(97.0, 88, 30),
    ));

    assert_eq!(checkpoint.outcome().status(), OutcomeStatus::Accepted);
    assert_eq!(checkpoint.candidates().len(), 2);
}

#[test]
fn an_outdated_revision_changes_nothing() {
    let mut checkpoint = Checkpoint::new(key());
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        2,
        measurement(97.0, 88, 30),
    ));
    let version = checkpoint.version();

    let outcome = checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(99.0, 70, 31),
    ));

    assert_eq!(
        outcome,
        SubmissionOutcome::Ignored(IgnoredReason::OutdatedRevision {
            current_revision: 2
        })
    );
    assert_eq!(checkpoint.version(), version);
    assert_eq!(checkpoint.candidates()[0].revision(), 2);
    assert_eq!(
        checkpoint.candidates()[0].measurement().spo2().percent(),
        97.0
    );
}

#[test]
fn a_newer_revision_replaces_the_candidate() {
    let mut checkpoint = Checkpoint::new(key());
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    ));
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        2,
        measurement(96.0, 90, 32),
    ));

    assert_eq!(checkpoint.candidates().len(), 1);
    assert_eq!(checkpoint.candidates()[0].revision(), 2);
    assert_eq!(
        checkpoint.candidates()[0].measurement().spo2().percent(),
        96.0
    );
}

#[test]
fn keeping_a_candidate_records_the_decision() {
    let mut checkpoint = Checkpoint::new(key());
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    ));
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0002,
        0x2000_0000_0000_4000_8000_0000_0000_0002,
        1,
        measurement(98.0, 84, 35),
    ));

    let decision = checkpoint
        .review(
            Uuid::from_u128(0x7000_0000_0000_4000_8000_0000_0000_0001),
            checkpoint.version(),
            ReviewSelection::KeepCandidate {
                reading_id: Uuid::from_u128(0x3000_0000_0000_4000_8000_0000_0000_0001),
                measurement: measurement(97.0, 88, 30),
            },
            REVIEWER,
            decided_at(),
        )
        .expect("the decision applies to the loaded snapshot");

    assert_eq!(checkpoint.outcome().status(), OutcomeStatus::Accepted);
    assert_eq!(checkpoint.decisions().len(), 1);
    assert_eq!(checkpoint.decisions()[0].reviewer(), REVIEWER);
    assert_eq!(
        decision.reviewed_version(),
        checkpoint.decisions()[0].reviewed_version()
    );
    match checkpoint.outcome() {
        CheckpointOutcome::Accepted(accepted) => {
            assert_eq!(accepted.source(), AcceptedSource::Device);
            assert_eq!(accepted.measurement().spo2().percent(), 97.0);
        }
        other => panic!("expected an accepted outcome, got {other:?}"),
    }
}

#[test]
fn discarding_every_candidate_yields_a_gap_and_keeps_the_submissions() {
    let mut checkpoint = Checkpoint::new(key());
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    ));
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0002,
        0x2000_0000_0000_4000_8000_0000_0000_0002,
        1,
        measurement(98.0, 84, 35),
    ));

    checkpoint
        .review(
            Uuid::from_u128(0x7000_0000_0000_4000_8000_0000_0000_0002),
            checkpoint.version(),
            ReviewSelection::DiscardAll,
            REVIEWER,
            decided_at(),
        )
        .expect("the decision applies to the loaded snapshot");

    assert_eq!(checkpoint.outcome().status(), OutcomeStatus::Discarded);
    assert!(checkpoint.outcome().accepted_measurement().is_none());
    assert_eq!(checkpoint.candidates().len(), 2);
    assert_eq!(checkpoint.decisions().len(), 1);
}

#[test]
fn a_manual_replacement_is_accepted_with_manual_source() {
    let mut checkpoint = Checkpoint::new(key());
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    ));
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0002,
        0x2000_0000_0000_4000_8000_0000_0000_0002,
        1,
        measurement(98.0, 84, 35),
    ));

    checkpoint
        .review(
            Uuid::from_u128(0x7000_0000_0000_4000_8000_0000_0000_0003),
            checkpoint.version(),
            ReviewSelection::EnterReplacement {
                measurement: measurement(98.0, 86, 32),
            },
            REVIEWER,
            decided_at(),
        )
        .expect("the decision applies to the loaded snapshot");

    match checkpoint.outcome() {
        CheckpointOutcome::Accepted(accepted) => {
            assert_eq!(accepted.source(), AcceptedSource::Manual);
            assert_eq!(accepted.measurement().spo2().percent(), 98.0);
            assert_eq!(accepted.measurement().heart_rate().beats_per_minute(), 86);
            assert!(accepted.reading_id().is_none());
        }
        other => panic!("expected an accepted outcome, got {other:?}"),
    }
}

#[test]
fn a_decision_against_an_outdated_snapshot_is_refused() {
    let mut checkpoint = Checkpoint::new(key());
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    ));
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0002,
        0x2000_0000_0000_4000_8000_0000_0000_0002,
        1,
        measurement(98.0, 84, 35),
    ));
    let loaded = checkpoint.version();

    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0003,
        0x2000_0000_0000_4000_8000_0000_0000_0003,
        1,
        measurement(96.0, 80, 40),
    ));

    let error = checkpoint
        .review(
            Uuid::from_u128(0x7000_0000_0000_4000_8000_0000_0000_0004),
            loaded,
            ReviewSelection::DiscardAll,
            REVIEWER,
            decided_at(),
        )
        .expect_err("the snapshot changed after the reviewer loaded it");

    assert!(matches!(error, ReviewError::StaleReview { .. }));
    assert!(checkpoint.decisions().is_empty());
}

#[test]
fn a_decision_on_a_resolved_checkpoint_is_refused() {
    let mut checkpoint = Checkpoint::new(key());
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    ));

    let error = checkpoint
        .review(
            Uuid::from_u128(0x7000_0000_0000_4000_8000_0000_0000_0005),
            checkpoint.version(),
            ReviewSelection::DiscardAll,
            REVIEWER,
            decided_at(),
        )
        .expect_err("a checkpoint with one candidate needs no review");

    assert_eq!(error, ReviewError::NotInReview);
}

#[test]
fn an_unknown_candidate_cannot_be_kept() {
    let mut checkpoint = Checkpoint::new(key());
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    ));
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0002,
        0x2000_0000_0000_4000_8000_0000_0000_0002,
        1,
        measurement(98.0, 84, 35),
    ));

    let error = checkpoint
        .review(
            Uuid::from_u128(0x7000_0000_0000_4000_8000_0000_0000_0006),
            checkpoint.version(),
            ReviewSelection::KeepCandidate {
                reading_id: Uuid::from_u128(0x3000_0000_0000_4000_8000_0000_0000_0099),
                measurement: measurement(97.0, 88, 30),
            },
            REVIEWER,
            decided_at(),
        )
        .expect_err("the candidate is not part of the checkpoint");

    assert!(matches!(error, ReviewError::UnknownCandidate { .. }));
}

#[test]
fn a_later_divergent_submission_reopens_review_and_keeps_the_earlier_decision() {
    let mut checkpoint = Checkpoint::new(key());
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    ));
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0002,
        0x2000_0000_0000_4000_8000_0000_0000_0001 + 1,
        1,
        measurement(98.0, 84, 35),
    ));
    checkpoint
        .review(
            Uuid::from_u128(0x7000_0000_0000_4000_8000_0000_0000_0007),
            checkpoint.version(),
            ReviewSelection::KeepCandidate {
                reading_id: Uuid::from_u128(0x3000_0000_0000_4000_8000_0000_0000_0001),
                measurement: measurement(97.0, 88, 30),
            },
            REVIEWER,
            decided_at(),
        )
        .expect("the decision applies to the loaded snapshot");

    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0003,
        0x2000_0000_0000_4000_8000_0000_0000_0003,
        1,
        measurement(95.0, 72, 45),
    ));

    assert_eq!(checkpoint.outcome().status(), OutcomeStatus::NeedsReview);
    assert_eq!(checkpoint.decisions().len(), 1);
    assert_eq!(checkpoint.candidates().len(), 3);
}

#[test]
fn an_equivalent_submission_after_a_decision_keeps_the_outcome() {
    let mut checkpoint = Checkpoint::new(key());
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    ));
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0002,
        0x2000_0000_0000_4000_8000_0000_0000_0002,
        1,
        measurement(98.0, 84, 35),
    ));
    checkpoint
        .review(
            Uuid::from_u128(0x7000_0000_0000_4000_8000_0000_0000_0008),
            checkpoint.version(),
            ReviewSelection::KeepCandidate {
                reading_id: Uuid::from_u128(0x3000_0000_0000_4000_8000_0000_0000_0001),
                measurement: measurement(97.0, 88, 30),
            },
            REVIEWER,
            decided_at(),
        )
        .expect("the decision applies to the loaded snapshot");

    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0004,
        0x2000_0000_0000_4000_8000_0000_0000_0004,
        1,
        measurement(97.0, 88, 30),
    ));

    assert_eq!(checkpoint.outcome().status(), OutcomeStatus::Accepted);
    assert_eq!(checkpoint.decisions().len(), 1);
    assert_eq!(checkpoint.candidates().len(), 3);
}

/// A decision the operator made.
fn decision(selection: ReviewSelection) -> ReviewDecision {
    ReviewDecision::new(
        Uuid::from_u128(0x7000_0000_0000_4000_8000_0000_0000_0001),
        decided_at(),
        REVIEWER,
        ReviewVersion::new(2),
        selection,
    )
}

#[test]
fn a_restored_checkpoint_without_decisions_takes_the_outcome_of_its_candidates() {
    let candidates = vec![
        candidate(
            0x3000_0000_0000_4000_8000_0000_0000_0001,
            0x2000_0000_0000_4000_8000_0000_0000_0001,
            1,
            measurement(97.0, 88, 30),
        ),
        candidate(
            0x3000_0000_0000_4000_8000_0000_0000_0002,
            0x2000_0000_0000_4000_8000_0000_0000_0002,
            1,
            measurement(98.0, 84, 35),
        ),
    ];

    let checkpoint = Checkpoint::restored(
        key(),
        ReviewVersion::new(3),
        candidates,
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );

    assert_eq!(checkpoint.outcome().status(), OutcomeStatus::NeedsReview);
}

#[test]
fn a_restored_checkpoint_with_a_kept_candidate_is_accepted() {
    let kept = candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    );
    let other = candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0002,
        0x2000_0000_0000_4000_8000_0000_0000_0002,
        1,
        measurement(98.0, 84, 35),
    );
    let decisions = vec![decision(ReviewSelection::KeepCandidate {
        reading_id: kept.reading_id(),
        measurement: *kept.measurement(),
    })];

    let checkpoint = Checkpoint::restored(
        key(),
        ReviewVersion::new(4),
        vec![kept.clone(), other],
        Vec::new(),
        decisions,
        Vec::new(),
    );

    assert_eq!(checkpoint.outcome().status(), OutcomeStatus::Accepted);
    let accepted = match checkpoint.outcome() {
        CheckpointOutcome::Accepted(accepted) => accepted,
        other => panic!("expected an accepted outcome, got {other:?}"),
    };
    assert_eq!(accepted.source(), AcceptedSource::Device);
}

#[test]
fn a_restored_checkpoint_with_a_discard_is_a_gap() {
    let candidates = vec![
        candidate(
            0x3000_0000_0000_4000_8000_0000_0000_0001,
            0x2000_0000_0000_4000_8000_0000_0000_0001,
            1,
            measurement(97.0, 88, 30),
        ),
        candidate(
            0x3000_0000_0000_4000_8000_0000_0000_0002,
            0x2000_0000_0000_4000_8000_0000_0000_0002,
            1,
            measurement(98.0, 84, 35),
        ),
    ];
    let discarded: Vec<Measurement> = candidates
        .iter()
        .map(|candidate| *candidate.measurement())
        .collect();

    let checkpoint = Checkpoint::restored(
        key(),
        ReviewVersion::new(4),
        candidates.clone(),
        Vec::new(),
        vec![decision(ReviewSelection::DiscardAll)],
        discarded,
    );

    assert_eq!(checkpoint.outcome().status(), OutcomeStatus::Discarded);
}

#[test]
fn a_later_candidate_reopens_the_review() {
    let kept = candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    );
    let later = candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0004,
        0x2000_0000_0000_4000_8000_0000_0000_0004,
        1,
        measurement(95.0, 70, 40),
    );
    let decisions = vec![decision(ReviewSelection::KeepCandidate {
        reading_id: kept.reading_id(),
        measurement: *kept.measurement(),
    })];

    let checkpoint = Checkpoint::restored(
        key(),
        ReviewVersion::new(5),
        vec![kept, later.clone()],
        vec![later],
        decisions,
        Vec::new(),
    );

    assert_eq!(checkpoint.outcome().status(), OutcomeStatus::NeedsReview);
}

#[test]
fn the_fields_the_versions_disagree_on_are_named() {
    let mut checkpoint = Checkpoint::new(key());
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    ));
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0002,
        0x2000_0000_0000_4000_8000_0000_0000_0002,
        1,
        measurement(98.0, 88, 30),
    ));

    assert_eq!(checkpoint.disagreements(), vec![ReadingField::Saturation]);
}

#[test]
fn versions_that_agree_disagree_on_nothing() {
    let mut checkpoint = Checkpoint::new(key());
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    ));
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0002,
        0x2000_0000_0000_4000_8000_0000_0000_0002,
        1,
        measurement(97.0, 88, 30),
    ));

    assert!(checkpoint.disagreements().is_empty());
}

#[test]
fn a_checkpoint_without_candidates_disagrees_on_nothing() {
    let checkpoint = Checkpoint::new(key());

    assert!(checkpoint.disagreements().is_empty());
}

#[test]
fn with_two_versions_neither_of_them_stands_out() {
    let mut checkpoint = Checkpoint::new(key());
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    ));
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0002,
        0x2000_0000_0000_4000_8000_0000_0000_0002,
        1,
        measurement(98.0, 84, 35),
    ));

    for candidate in checkpoint.candidates() {
        assert!(checkpoint.minority_fields(candidate).is_empty());
    }
}

#[test]
fn with_three_versions_the_one_that_stands_out_is_marked() {
    let mut checkpoint = Checkpoint::new(key());
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    ));
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0002,
        0x2000_0000_0000_4000_8000_0000_0000_0002,
        1,
        measurement(97.0, 88, 30),
    ));
    checkpoint.submit(candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0003,
        0x2000_0000_0000_4000_8000_0000_0000_0003,
        1,
        measurement(95.0, 88, 30),
    ));

    let candidates = checkpoint.candidates();
    assert!(checkpoint.minority_fields(&candidates[0]).is_empty());
    assert!(checkpoint.minority_fields(&candidates[1]).is_empty());
    assert_eq!(
        checkpoint.minority_fields(&candidates[2]),
        vec![ReadingField::Saturation]
    );
}

#[test]
fn a_later_candidate_that_agrees_keeps_the_outcome() {
    let kept = candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0001,
        0x2000_0000_0000_4000_8000_0000_0000_0001,
        1,
        measurement(97.0, 88, 30),
    );
    let later = candidate(
        0x3000_0000_0000_4000_8000_0000_0000_0004,
        0x2000_0000_0000_4000_8000_0000_0000_0004,
        1,
        measurement(97.0, 88, 30),
    );
    let decisions = vec![decision(ReviewSelection::KeepCandidate {
        reading_id: kept.reading_id(),
        measurement: *kept.measurement(),
    })];

    let checkpoint = Checkpoint::restored(
        key(),
        ReviewVersion::new(5),
        vec![kept, later.clone()],
        vec![later],
        decisions,
        Vec::new(),
    );

    assert_eq!(checkpoint.outcome().status(), OutcomeStatus::Accepted);
}
