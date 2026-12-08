//! Pairing a phone with the shared subject.
//!
//! The operator issues a short-lived code, the dashboard renders it as a QR code and the
//! phone claims it once. A phone that already enrolled keeps its device and asks for a
//! fresh credential instead of claiming a second device. A device credential only ever
//! covers the ingestion of readings.

use chrono::{DateTime, Utc};
use uuid::Uuid;

/// How long a pairing code stays usable, in seconds.
pub const PAIRING_CODE_LIFETIME_SECONDS: i64 = 300;

/// The version of the pairing payload the dashboard renders.
pub const PAIRING_QR_VERSION: u8 = 1;

/// The shortest pairing code the service accepts.
pub const MINIMUM_CODE_LENGTH: usize = 22;

/// The longest pairing code the service accepts.
pub const MAXIMUM_CODE_LENGTH: usize = 128;

/// A pairing code that the operator issued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingCode {
    secret: String,
    expires_at: DateTime<Utc>,
}

impl PairingCode {
    pub fn new(secret: String, expires_at: DateTime<Utc>) -> Self {
        Self { secret, expires_at }
    }

    /// The secret the phone sends.
    pub fn secret(&self) -> &str {
        &self.secret
    }

    /// The moment the code stops working.
    pub fn expires_at(&self) -> DateTime<Utc> {
        self.expires_at
    }

    /// Reports whether the code may still be claimed.
    pub fn is_usable(&self, now: DateTime<Utc>) -> bool {
        self.expires_at > now
    }
}

/// The payload the dashboard renders as a QR code.
///
/// The endpoint and the fingerprint of the server key let the phone tell a new address
/// of the same backend from another backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingQr {
    endpoint: String,
    server_key_sha256: String,
    pairing_code: String,
    expires_at: DateTime<Utc>,
}

impl PairingQr {
    pub fn new(
        endpoint: String,
        server_key_sha256: String,
        pairing_code: String,
        expires_at: DateTime<Utc>,
    ) -> Self {
        Self {
            endpoint,
            server_key_sha256,
            pairing_code,
            expires_at,
        }
    }

    /// The version of the payload.
    pub fn version(&self) -> u8 {
        PAIRING_QR_VERSION
    }

    /// The base URL of the API, including the port when it is not the default.
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// The fingerprint of the public key of the backend.
    pub fn server_key_sha256(&self) -> &str {
        &self.server_key_sha256
    }

    /// The secret the phone claims.
    pub fn pairing_code(&self) -> &str {
        &self.pairing_code
    }

    /// The moment the code stops working.
    pub fn expires_at(&self) -> DateTime<Utc> {
        self.expires_at
    }
}

/// What the backend knows about the phone that claims a code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KnownDevice {
    /// The phone was never seen here.
    Unknown,
    /// The phone is enrolled and may ask for a fresh credential.
    Enrolled { device_id: Uuid },
    /// The phone was revoked and has to be paired as a new device.
    Revoked { device_id: Uuid },
}

/// What a claim does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimDecision {
    /// The phone is new and gets a device of its own.
    Enroll,
    /// The phone is known and gets its device back with a fresh credential.
    Reconnect { device_id: Uuid },
    /// The claim is refused.
    Refuse(ClaimRefusal),
}

/// Why a claim is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimRefusal {
    /// The code was already claimed or it expired.
    CodeUnavailable,
    /// The phone named a device that this backend does not know.
    UnknownDevice,
    /// The phone named a device that the operator revoked.
    RevokedDevice,
}

/// Decides what a claim of a pairing code does.
///
/// A code is used once and only before it expires. A phone that names a device it
/// already holds gets that device back with a fresh credential, so a fresh code after
/// an address change never creates a second device.
pub fn decide_claim(
    code: &PairingCode,
    known_device: KnownDevice,
    now: DateTime<Utc>,
) -> ClaimDecision {
    if !code.is_usable(now) {
        return ClaimDecision::Refuse(ClaimRefusal::CodeUnavailable);
    }

    match known_device {
        KnownDevice::Unknown => ClaimDecision::Enroll,
        KnownDevice::Enrolled { device_id } => ClaimDecision::Reconnect { device_id },
        KnownDevice::Revoked { .. } => ClaimDecision::Refuse(ClaimRefusal::RevokedDevice),
    }
}

/// What a device may do with its credential.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevicePrivilege {
    /// The device may upload its readings and nothing else.
    Ingestion,
}

/// An operation a device or an operator wants to perform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceOperation {
    /// Uploading reading revisions.
    UploadReadings,
    /// Reading the health data of the subject.
    ReadHealthData,
    /// Deciding the outcome of a checkpoint.
    ReviewCheckpoint,
    /// Issuing a pairing code.
    IssuePairingCode,
}

/// Reports whether the privilege covers the operation.
///
/// A device credential only covers the ingestion of readings. It never opens the health
/// data of the subject, the review of a checkpoint or the pairing of another phone.
pub fn allows(privilege: DevicePrivilege, operation: DeviceOperation) -> bool {
    matches!(
        (privilege, operation),
        (DevicePrivilege::Ingestion, DeviceOperation::UploadReadings)
    )
}

/// Reports whether the secret has the shape of a pairing code.
pub fn is_valid_code(secret: &str) -> bool {
    secret.len() >= MINIMUM_CODE_LENGTH
        && secret.len() <= MAXIMUM_CODE_LENGTH
        && secret.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        })
}

/// Reports whether the fingerprint has the shape of a server key fingerprint.
pub fn is_valid_fingerprint(fingerprint: &str) -> bool {
    fingerprint.len() == 43
        && fingerprint.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn code_at(now: DateTime<Utc>, offset: Duration) -> PairingCode {
        PairingCode::new(
            "a_pairing_code_of_the_right_length".to_string(),
            now + offset,
        )
    }

    #[test]
    fn a_code_works_until_it_expires() {
        let now = Utc::now();
        let code = code_at(now, Duration::seconds(60));
        assert!(code.is_usable(now));

        let expired = code_at(now, Duration::seconds(-1));
        assert!(!expired.is_usable(now));
    }

    #[test]
    fn a_new_phone_is_enrolled() {
        let now = Utc::now();
        let code = code_at(now, Duration::seconds(60));
        assert_eq!(
            decide_claim(&code, KnownDevice::Unknown, now),
            ClaimDecision::Enroll
        );
    }

    #[test]
    fn a_known_phone_keeps_its_device() {
        let now = Utc::now();
        let code = code_at(now, Duration::seconds(60));
        let device_id = Uuid::new_v4();
        assert_eq!(
            decide_claim(&code, KnownDevice::Enrolled { device_id }, now),
            ClaimDecision::Reconnect { device_id }
        );
    }

    #[test]
    fn an_expired_code_is_refused() {
        let now = Utc::now();
        let code = code_at(now, Duration::seconds(-1));
        assert_eq!(
            decide_claim(&code, KnownDevice::Unknown, now),
            ClaimDecision::Refuse(ClaimRefusal::CodeUnavailable)
        );
    }

    #[test]
    fn a_revoked_phone_may_not_come_back() {
        let now = Utc::now();
        let code = code_at(now, Duration::seconds(60));
        assert_eq!(
            decide_claim(
                &code,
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

    #[test]
    fn a_code_has_the_expected_shape() {
        assert!(is_valid_code("a_pairing_code_of_the_right_length"));
        assert!(!is_valid_code("too short"));
        assert!(!is_valid_code("a code with spaces and 30 characters!!"));
    }

    #[test]
    fn a_fingerprint_has_the_expected_shape() {
        assert!(is_valid_fingerprint(
            "RBNvo1WzZ4oRRq0W9-hknpT7T8If536DEMBg9hyq_4o"
        ));
        assert!(!is_valid_fingerprint("too short"));
    }
}
