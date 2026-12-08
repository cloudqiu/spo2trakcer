use chrono::NaiveDate;
use uuid::Uuid;

/// The four measurement contexts of a tracking day. The codes are stable across languages
/// and appear in storage and API payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CheckpointId {
    MorningQuiet,
    Lunchtime,
    Movement,
    SleepTime,
}

impl CheckpointId {
    /// The checkpoints in the order of a tracking day.
    pub const ALL: [CheckpointId; 4] = [
        CheckpointId::MorningQuiet,
        CheckpointId::Lunchtime,
        CheckpointId::Movement,
        CheckpointId::SleepTime,
    ];

    /// The language-independent identifier stored in the database and sent over the wire.
    pub fn code(self) -> &'static str {
        match self {
            CheckpointId::MorningQuiet => "morning_quiet",
            CheckpointId::Lunchtime => "lunchtime",
            CheckpointId::Movement => "movement",
            CheckpointId::SleepTime => "sleep_time",
        }
    }

    /// Reads a checkpoint from its stored code.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|id| id.code() == code)
    }
}

/// Identifies one checkpoint of one subject on one tracking day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CheckpointKey {
    subject_id: Uuid,
    tracking_date: NaiveDate,
    checkpoint_id: CheckpointId,
}

impl CheckpointKey {
    pub fn new(subject_id: Uuid, tracking_date: NaiveDate, checkpoint_id: CheckpointId) -> Self {
        Self {
            subject_id,
            tracking_date,
            checkpoint_id,
        }
    }

    pub fn subject_id(&self) -> Uuid {
        self.subject_id
    }

    pub fn tracking_date(&self) -> NaiveDate {
        self.tracking_date
    }

    pub fn checkpoint_id(&self) -> CheckpointId {
        self.checkpoint_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkpoint_codes_are_stable_and_ordered() {
        let codes: Vec<&str> = CheckpointId::ALL.iter().map(|id| id.code()).collect();
        assert_eq!(
            codes,
            vec!["morning_quiet", "lunchtime", "movement", "sleep_time"]
        );
    }

    #[test]
    fn checkpoint_codes_round_trip() {
        for id in CheckpointId::ALL {
            assert_eq!(CheckpointId::from_code(id.code()), Some(id));
        }
        assert_eq!(CheckpointId::from_code("unknown"), None);
    }
}
