use chrono::{DateTime, Utc};
use chrono_tz::{OffsetComponents, Tz};

/// SpO₂ as a percentage with at most one decimal place.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct SpO2 {
    percent: f64,
}

impl SpO2 {
    pub fn new(percent: f64) -> Result<Self, MeasurementError> {
        if !(0.0..=100.0).contains(&percent) {
            return Err(MeasurementError::OutOfRange);
        }
        let tenths = percent * 10.0;
        if (tenths - tenths.round()).abs() > 1e-9 {
            return Err(MeasurementError::TooPrecise);
        }
        Ok(Self { percent })
    }

    pub fn percent(self) -> f64 {
        self.percent
    }
}

/// Heart rate in beats per minute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct HeartRate {
    beats_per_minute: u16,
}

impl HeartRate {
    pub fn new(beats_per_minute: u16) -> Result<Self, MeasurementError> {
        if beats_per_minute == 0 {
            return Err(MeasurementError::OutOfRange);
        }
        Ok(Self { beats_per_minute })
    }

    pub fn beats_per_minute(self) -> u16 {
        self.beats_per_minute
    }
}

/// One spot measurement: the two values, the instant it was taken, and the time zone and
/// offset the recorder entered it with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measurement {
    spo2: SpO2,
    heart_rate: HeartRate,
    measured_at: DateTime<Utc>,
    entered_zone: Tz,
    entered_offset_minutes: i32,
}

impl Measurement {
    /// Builds a measurement, rejecting an offset that does not match the entered zone.
    pub fn new(
        spo2: SpO2,
        heart_rate: HeartRate,
        measured_at: DateTime<Utc>,
        entered_zone: Tz,
        entered_offset_minutes: i32,
    ) -> Result<Self, MeasurementError> {
        let local = measured_at.with_timezone(&entered_zone);
        let zone_offset = local.offset();
        let offset_seconds =
            zone_offset.base_utc_offset().num_seconds() + zone_offset.dst_offset().num_seconds();
        let expected = (offset_seconds / 60) as i32;
        if expected != entered_offset_minutes {
            return Err(MeasurementError::OffsetMismatch {
                expected_minutes: expected,
                actual_minutes: entered_offset_minutes,
            });
        }
        Ok(Self {
            spo2,
            heart_rate,
            measured_at,
            entered_zone,
            entered_offset_minutes,
        })
    }

    pub fn spo2(&self) -> SpO2 {
        self.spo2
    }

    pub fn heart_rate(&self) -> HeartRate {
        self.heart_rate
    }

    pub fn measured_at(&self) -> DateTime<Utc> {
        self.measured_at
    }

    pub fn entered_zone(&self) -> Tz {
        self.entered_zone
    }

    pub fn entered_offset_minutes(&self) -> i32 {
        self.entered_offset_minutes
    }

    /// Two measurements describe the same reading when their values and their instant match.
    /// The entered zone and offset are the recorder's context and do not affect the
    /// comparison, so two phones may report one reading in different local times.
    pub fn same_reading_as(&self, other: &Measurement) -> bool {
        self.spo2 == other.spo2
            && self.heart_rate == other.heart_rate
            && self.measured_at == other.measured_at
    }
}

/// Why a measurement was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeasurementError {
    OutOfRange,
    TooPrecise,
    OffsetMismatch {
        expected_minutes: i32,
        actual_minutes: i32,
    },
}

impl std::fmt::Display for MeasurementError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MeasurementError::OutOfRange => write!(formatter, "the value is outside its range"),
            MeasurementError::TooPrecise => {
                write!(formatter, "the value has more than one decimal place")
            }
            MeasurementError::OffsetMismatch {
                expected_minutes,
                actual_minutes,
            } => write!(
                formatter,
                "the entered offset {actual_minutes} does not match the zone offset {expected_minutes}"
            ),
        }
    }
}

impl std::error::Error for MeasurementError {}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn measurement_at(iso: &str, offset_minutes: i32) -> Result<Measurement, MeasurementError> {
        let measured_at = chrono::DateTime::parse_from_rfc3339(iso)
            .expect("a valid instant")
            .with_timezone(&Utc);
        Measurement::new(
            SpO2::new(97.5)?,
            HeartRate::new(67)?,
            measured_at,
            Tz::Asia__Shanghai,
            offset_minutes,
        )
    }

    #[test]
    fn accepts_a_value_with_one_decimal_place() {
        let spo2 = SpO2::new(97.5).expect("a valid percentage");
        assert!((spo2.percent() - 97.5).abs() < f64::EPSILON);
        assert!(SpO2::new(98.0).is_ok());
        assert!(SpO2::new(98.25).is_err());
        assert!(SpO2::new(100.5).is_err());
        assert!(SpO2::new(-1.0).is_err());
        assert!(SpO2::new(101.0).is_err());
    }

    #[test]
    fn rejects_a_heart_rate_of_zero() {
        assert!(HeartRate::new(0).is_err());
        assert!(HeartRate::new(67).is_ok());
    }

    #[test]
    fn rejects_an_offset_that_does_not_match_the_zone() {
        let error = measurement_at("2026-12-06T16:20:00Z", 0).expect_err("an offset mismatch");
        assert_eq!(
            error,
            MeasurementError::OffsetMismatch {
                expected_minutes: 480,
                actual_minutes: 0
            }
        );
        assert!(measurement_at("2026-12-06T16:20:00Z", 480).is_ok());
    }

    #[test]
    fn readings_match_on_their_values_and_instant() {
        let shanghai = measurement_at("2026-12-06T16:20:00Z", 480).expect("a valid measurement");
        let same_instant_other_zone = Measurement::new(
            SpO2::new(97.5).unwrap(),
            HeartRate::new(67).unwrap(),
            Utc.with_ymd_and_hms(2026, 12, 6, 16, 20, 0).unwrap(),
            Tz::Asia__Tokyo,
            540,
        )
        .expect("a valid measurement");
        let other_values = Measurement::new(
            SpO2::new(96.5).unwrap(),
            HeartRate::new(67).unwrap(),
            Utc.with_ymd_and_hms(2026, 12, 6, 16, 20, 0).unwrap(),
            Tz::Asia__Shanghai,
            480,
        )
        .expect("a valid measurement");

        assert!(shanghai.same_reading_as(&same_instant_other_zone));
        assert!(!shanghai.same_reading_as(&other_values));
    }

    #[test]
    fn keeps_the_measurement_instant_in_utc() {
        let measurement = measurement_at("2026-12-06T16:20:00Z", 480).expect("a valid measurement");
        assert_eq!(
            measurement.measured_at(),
            Utc.with_ymd_and_hms(2026, 12, 6, 16, 20, 0).unwrap()
        );
        assert_eq!(measurement.entered_zone(), Tz::Asia__Shanghai);
    }
}
