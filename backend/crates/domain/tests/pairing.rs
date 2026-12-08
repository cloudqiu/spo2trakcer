//! The pairing rules of the domain crate.

use chrono::{Duration, Utc};
use spo2_tracker_domain::pairing::{
    allows, decide_claim, ClaimDecision, ClaimRefusal, DeviceOperation, DevicePrivilege,
    KnownDevice, PairingCode,
};
use uuid::Uuid;

fn code(lifetime: Duration) -> PairingCode {
    PairingCode::new(
        "a_pairing_code_of_the_right_length".to_string(),
        Utc::now() + lifetime,
    )
}

#[test]
fn a_new_phone_is_enrolled() {
    let now = Utc::now();
    assert_eq!(
        decide_claim(&code(Duration::seconds(60)), KnownDevice::Unknown, now),
        ClaimDecision::Enroll
    );
}

#[test]
fn a_known_phone_keeps_its_device() {
    let now = Utc::now();
    let device_id = Uuid::new_v4();
    assert_eq!(
        decide_claim(
            &code(Duration::seconds(60)),
            KnownDevice::Enrolled { device_id },
            now
        ),
        ClaimDecision::Reconnect { device_id }
    );
}

#[test]
fn an_expired_code_is_refused() {
    let now = Utc::now();
    assert_eq!(
        decide_claim(&code(Duration::seconds(-1)), KnownDevice::Unknown, now),
        ClaimDecision::Refuse(ClaimRefusal::CodeUnavailable)
    );
}

#[test]
fn a_revoked_phone_may_not_come_back() {
    let now = Utc::now();
    assert_eq!(
        decide_claim(
            &code(Duration::seconds(60)),
            KnownDevice::Revoked {
                device_id: Uuid::new_v4()
            },
            now
        ),
        ClaimDecision::Refuse(ClaimRefusal::RevokedDevice)
    );
}

#[test]
fn a_device_credential_only_covers_the_ingestion() {
    assert!(allows(
        DevicePrivilege::Ingestion,
        DeviceOperation::UploadReadings
    ));
    assert!(!allows(
        DevicePrivilege::Ingestion,
        DeviceOperation::ReadHealthData
    ));
    assert!(!allows(
        DevicePrivilege::Ingestion,
        DeviceOperation::ReviewCheckpoint
    ));
    assert!(!allows(
        DevicePrivilege::Ingestion,
        DeviceOperation::IssuePairingCode
    ));
}
