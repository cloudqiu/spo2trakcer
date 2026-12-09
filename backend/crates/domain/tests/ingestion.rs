//! The rules that decide what an uploaded revision does.

use chrono::{NaiveDate, TimeZone, Utc};
use spo2_tracker_domain::checkpoint::{CheckpointId, CheckpointKey};
use spo2_tracker_domain::ingestion::{
    decide_revision, KnownReading, Rejection, RevisionOutcome, StoredRevision,
};
use spo2_tracker_domain::measurement::{HeartRate, Measurement, SpO2};
use spo2_tracker_domain::reading::ReadingRevision;
use spo2_tracker_domain::reconciliation::{Candidate, Checkpoint, OutcomeStatus};
use uuid::Uuid;

/// A measurement of the morning of a tracking day.
fn measurement(percent: f64, beats: u16) -> Measurement {
    Measurement::new(
        SpO2::new(percent).expect("a valid percentage"),
        HeartRate::new(beats).expect("a valid heart rate"),
        Utc.with_ymd_and_hms(2026, 12, 6, 16, 20, 0).unwrap(),
        chrono_tz::Tz::Asia__Shanghai,
        480,
    )
    .expect("a valid measurement")
}

/// The checkpoint of the morning of a tracking day.
fn checkpoint() -> CheckpointKey {
    CheckpointKey::new(
        Uuid::new_v4(),
        NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(),
        CheckpointId::MorningQuiet,
    )
}

/// A revision of a reading.
fn revision(key: CheckpointKey, number: u32, value: Measurement) -> ReadingRevision {
    ReadingRevision::new(Uuid::new_v4(), key, number, value).expect("a valid revision")
}

#[test]
fn an_unseen_reading_is_stored() {
    let incoming = revision(checkpoint(), 1, measurement(97.5, 67));

    assert_eq!(
        decide_revision(&KnownReading::Unknown, &incoming, None),
        RevisionOutcome::Stored
    );
}

#[test]
fn an_identical_retry_is_a_duplicate() {
    let key = checkpoint();
    let value = measurement(97.5, 67);
    let incoming = revision(key, 1, value);
    let known = KnownReading::Existing {
        current_revision: 1,
        checkpoint: key,
    };
    let stored = StoredRevision {
        revision: 1,
        measurement: value,
    };

    assert_eq!(
        decide_revision(&known, &incoming, Some(&stored)),
        RevisionOutcome::Duplicate
    );
}

#[test]
fn the_same_revision_key_with_other_values_is_refused() {
    let key = checkpoint();
    let incoming = revision(key, 1, measurement(96.5, 67));
    let known = KnownReading::Existing {
        current_revision: 1,
        checkpoint: key,
    };
    let stored = StoredRevision {
        revision: 1,
        measurement: measurement(97.5, 67),
    };

    assert_eq!(
        decide_revision(&known, &incoming, Some(&stored)),
        RevisionOutcome::Rejected(Rejection::RevisionPayloadMismatch)
    );
}

#[test]
fn an_older_revision_does_not_replace_a_newer_one() {
    let key = checkpoint();
    let incoming = revision(key, 1, measurement(97.5, 67));
    let known = KnownReading::Existing {
        current_revision: 2,
        checkpoint: key,
    };

    assert_eq!(
        decide_revision(&known, &incoming, None),
        RevisionOutcome::Superseded
    );
}

#[test]
fn a_newer_revision_advances_the_reading() {
    let key = checkpoint();
    let incoming = revision(key, 3, measurement(97.5, 67));
    let known = KnownReading::Existing {
        current_revision: 2,
        checkpoint: key,
    };

    assert_eq!(
        decide_revision(&known, &incoming, None),
        RevisionOutcome::Stored
    );
}

#[test]
fn a_reading_keeps_its_checkpoint() {
    let key = checkpoint();
    let other = CheckpointKey::new(
        key.subject_id(),
        key.tracking_date(),
        CheckpointId::Lunchtime,
    );
    let incoming = revision(other, 2, measurement(97.5, 67));
    let known = KnownReading::Existing {
        current_revision: 1,
        checkpoint: key,
    };

    assert_eq!(
        decide_revision(&known, &incoming, None),
        RevisionOutcome::Rejected(Rejection::ReadingCheckpointMismatch)
    );
}

#[test]
fn candidates_that_agree_share_the_outcome() {
    let value = measurement(97.5, 67);
    let candidates = vec![
        Candidate::new(Uuid::new_v4(), Uuid::new_v4(), 1, value).expect("a candidate"),
        Candidate::new(Uuid::new_v4(), Uuid::new_v4(), 1, value).expect("a candidate"),
    ];

    let outcome = Checkpoint::outcome_of_candidates(&candidates);

    assert_eq!(outcome.status(), OutcomeStatus::Accepted);
}

#[test]
fn candidates_that_differ_need_a_review() {
    let candidates = vec![
        Candidate::new(Uuid::new_v4(), Uuid::new_v4(), 1, measurement(97.5, 67))
            .expect("a candidate"),
        Candidate::new(Uuid::new_v4(), Uuid::new_v4(), 1, measurement(96.5, 67))
            .expect("a candidate"),
    ];

    let outcome = Checkpoint::outcome_of_candidates(&candidates);

    assert_eq!(outcome.status(), OutcomeStatus::NeedsReview);
}

#[test]
fn a_checkpoint_without_candidates_is_missing() {
    assert_eq!(
        Checkpoint::outcome_of_candidates(&[]).status(),
        OutcomeStatus::Missing
    );
}
