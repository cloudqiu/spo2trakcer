use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Tz;
use uuid::Uuid;

/// The person whose readings are tracked. The tracking time zone decides which calendar day
/// a measurement belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subject {
    id: Uuid,
    tracking_time_zone: Tz,
}

impl Subject {
    pub fn new(id: Uuid, tracking_time_zone: Tz) -> Self {
        Self {
            id,
            tracking_time_zone,
        }
    }

    pub fn id(&self) -> Uuid {
        self.id
    }

    pub fn tracking_time_zone(&self) -> Tz {
        self.tracking_time_zone
    }

    /// The tracking day of an instant in the subject's time zone.
    pub fn tracking_date(&self, instant: DateTime<Utc>) -> NaiveDate {
        instant.with_timezone(&self.tracking_time_zone).date_naive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn the_tracking_date_follows_the_subject_time_zone() {
        let subject = Subject::new(Uuid::new_v4(), Tz::Asia__Shanghai);
        let instant = Utc.with_ymd_and_hms(2026, 12, 6, 16, 20, 0).unwrap();

        assert_eq!(
            subject.tracking_date(instant),
            NaiveDate::from_ymd_opt(2026, 12, 7).unwrap()
        );
    }
}
