//! The ingestion of reading revisions.
//!
//! A phone uploads immutable revisions of its readings. The backend stores every
//! revision it receives, but only the newest one of a reading is the candidate of its
//! checkpoint. An exact retry changes nothing, an older revision is kept for the history
//! and never replaces a newer one.

use super::checkpoint::CheckpointKey;
use super::measurement::Measurement;
use super::reading::ReadingRevision;

/// What the store knows about a reading before a revision arrives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KnownReading {
    /// The reading was never seen here.
    Unknown,
    /// The reading exists with its newest revision.
    Existing {
        /// The newest revision that was stored.
        current_revision: u32,
        /// The checkpoint the reading belongs to. It never changes.
        checkpoint: CheckpointKey,
    },
}

/// A revision that was stored before.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredRevision {
    pub revision: u32,
    pub measurement: Measurement,
}

/// Why a revision was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    /// The revision key was used before with other values.
    RevisionPayloadMismatch,
    /// The reading moved to another checkpoint.
    ReadingCheckpointMismatch,
    /// The measurement itself is not usable.
    InvalidMeasurement,
}

/// What happens to an incoming revision.
#[derive(Debug, Clone, PartialEq)]
pub enum RevisionOutcome {
    /// The revision advances the reading.
    Stored,
    /// The very same revision was stored before with the same values.
    Duplicate,
    /// The revision is older than the newest one of the reading and is kept for the history.
    Superseded,
    /// The revision is refused.
    Rejected(Rejection),
}

/// Decides what happens to an incoming revision.
///
/// The checkpoint of a reading is fixed, so a revision that moves the reading to another
/// checkpoint is refused. A revision that was stored before is a duplicate when its values
/// are the same and a mismatch when they are not. A new revision advances the reading when
/// it is newer than the stored one and joins the history when it is older.
pub fn decide_revision(
    known: &KnownReading,
    incoming: &ReadingRevision,
    repeated: Option<&StoredRevision>,
) -> RevisionOutcome {
    if let KnownReading::Existing { checkpoint, .. } = known {
        if *checkpoint != incoming.checkpoint() {
            return RevisionOutcome::Rejected(Rejection::ReadingCheckpointMismatch);
        }
    }

    if let Some(stored) = repeated {
        return if stored.measurement.same_reading_as(incoming.measurement()) {
            RevisionOutcome::Duplicate
        } else {
            RevisionOutcome::Rejected(Rejection::RevisionPayloadMismatch)
        };
    }

    match known {
        KnownReading::Unknown => RevisionOutcome::Stored,
        KnownReading::Existing {
            current_revision, ..
        } => {
            if incoming.revision() > *current_revision {
                RevisionOutcome::Stored
            } else {
                RevisionOutcome::Superseded
            }
        }
    }
}
