use uuid::Uuid;

use super::checkpoint::CheckpointKey;
use super::measurement::Measurement;

/// An immutable version of a reading. An edit keeps the reading ID and increments the
/// revision number.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadingRevision {
    reading_id: Uuid,
    checkpoint: CheckpointKey,
    revision: u32,
    measurement: Measurement,
}

impl ReadingRevision {
    pub fn new(
        reading_id: Uuid,
        checkpoint: CheckpointKey,
        revision: u32,
        measurement: Measurement,
    ) -> Result<Self, RevisionError> {
        if revision == 0 {
            return Err(RevisionError::NonPositive);
        }
        Ok(Self {
            reading_id,
            checkpoint,
            revision,
            measurement,
        })
    }

    pub fn reading_id(&self) -> Uuid {
        self.reading_id
    }

    pub fn checkpoint(&self) -> CheckpointKey {
        self.checkpoint
    }

    pub fn revision(&self) -> u32 {
        self.revision
    }

    pub fn measurement(&self) -> &Measurement {
        &self.measurement
    }

    /// The next version of the same reading.
    pub fn revise(&self, measurement: Measurement) -> Result<Self, RevisionError> {
        Self::new(
            self.reading_id,
            self.checkpoint,
            self.revision.saturating_add(1),
            measurement,
        )
    }
}

/// Why a reading revision was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevisionError {
    NonPositive,
}

impl std::fmt::Display for RevisionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RevisionError::NonPositive => write!(formatter, "the revision number must be positive"),
        }
    }
}

impl std::error::Error for RevisionError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkpoint::CheckpointId;
    use crate::measurement::{HeartRate, SpO2};
    use chrono::{NaiveDate, TimeZone, Utc};
    use chrono_tz::Tz;

    fn revision() -> ReadingRevision {
        let measured_at = Utc.with_ymd_and_hms(2026, 12, 6, 16, 20, 0).unwrap();
        let measurement = Measurement::new(
            SpO2::new(97.5).unwrap(),
            HeartRate::new(67).unwrap(),
            measured_at,
            Tz::Asia__Shanghai,
            480,
        )
        .unwrap();
        ReadingRevision::new(
            Uuid::new_v4(),
            CheckpointKey::new(
                Uuid::new_v4(),
                NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(),
                CheckpointId::SleepTime,
            ),
            1,
            measurement,
        )
        .unwrap()
    }

    #[test]
    fn an_edit_keeps_the_reading_and_advances_the_revision() {
        let original = revision();
        let edited = original.revise(*original.measurement()).expect("an edit");

        assert_eq!(edited.reading_id(), original.reading_id());
        assert_eq!(edited.checkpoint(), original.checkpoint());
        assert_eq!(edited.revision(), 2);
    }

    #[test]
    fn rejects_a_revision_number_of_zero() {
        let measurement = revision();
        let error = ReadingRevision::new(
            Uuid::new_v4(),
            revision().checkpoint(),
            0,
            *measurement.measurement(),
        )
        .expect_err("a non-positive revision");
        assert_eq!(error, RevisionError::NonPositive);
    }
}
