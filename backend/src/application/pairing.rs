//! Pairing a phone with the shared subject.
//!
//! The operator issues a short-lived code, the phone claims it once and receives its
//! upload credential. A phone that already holds a device asks for a fresh credential
//! instead of claiming a second one, so a fresh code after an address change never
//! duplicates a device.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use spo2_tracker_domain::pairing::{
    self, ClaimDecision, ClaimRefusal, KnownDevice, PairingCode, PairingQr,
    PAIRING_CODE_LIFETIME_SECONDS,
};

use super::auth::hash_token;
use super::ports::{DeviceStore, StorageFailure, StoredDevice, StoredPairingCode};

/// Why a pairing request failed.
#[derive(Debug)]
pub enum PairingError {
    /// The code was already claimed or it expired.
    CodeUnavailable,
    /// The phone named a device that this backend does not know.
    UnknownDevice,
    /// The phone named a device that the operator revoked.
    RevokedDevice,
    /// The request itself was malformed.
    InvalidRequest(String),
    /// The store failed.
    Storage(StorageFailure),
}

/// What a phone sends to claim a code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimRequest {
    pub pairing_code: String,
    pub device_label: String,
    /// The device the phone already holds, when it pairs again.
    pub device_id: Option<String>,
}

/// What a phone receives after a claim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enrollment {
    pub subject_id: String,
    pub subject_time_zone: String,
    pub device_id: String,
    pub upload_token: String,
}

/// The pairing use cases.
pub struct Pairing<S> {
    store: S,
}

impl<S: DeviceStore> Pairing<S> {
    pub fn new(store: S) -> Self {
        Self { store }
    }

    /// Issues a short-lived code and describes the QR payload of it.
    pub async fn issue_code(
        &self,
        endpoint: String,
        server_key_sha256: String,
        now: DateTime<Utc>,
    ) -> Result<PairingQr, PairingError> {
        let secret = new_secret();
        let expires_at = now + Duration::seconds(PAIRING_CODE_LIFETIME_SECONDS);

        self.store
            .save_pairing_code(StoredPairingCode {
                id: Uuid::new_v4().to_string(),
                code_hash: hash_token(&secret),
                created_at: now,
                expires_at,
                claimed_at: None,
                claimed_device_id: None,
            })
            .await
            .map_err(PairingError::Storage)?;

        Ok(PairingQr::new(
            endpoint,
            server_key_sha256,
            secret,
            expires_at,
        ))
    }

    /// Claims a code for a phone.
    pub async fn claim(
        &self,
        request: ClaimRequest,
        now: DateTime<Utc>,
    ) -> Result<Enrollment, PairingError> {
        if !pairing::is_valid_code(&request.pairing_code) {
            return Err(PairingError::InvalidRequest(
                "the pairing code has the wrong shape".to_string(),
            ));
        }
        let label = request.device_label.trim();
        if label.is_empty() {
            return Err(PairingError::InvalidRequest(
                "the device label is empty".to_string(),
            ));
        }

        let stored = self
            .store
            .load_pairing_code(hash_token(&request.pairing_code))
            .await
            .map_err(PairingError::Storage)?;
        let Some(stored) = stored else {
            return Err(PairingError::CodeUnavailable);
        };

        let known = match &request.device_id {
            Some(device_id) => {
                let device = self
                    .store
                    .load_device(device_id.clone())
                    .await
                    .map_err(PairingError::Storage)?;
                match device {
                    Some(device) => {
                        let device_id =
                            Uuid::parse_str(&device.id).map_err(|_| PairingError::UnknownDevice)?;
                        if device.revoked_at.is_some() {
                            KnownDevice::Revoked { device_id }
                        } else {
                            KnownDevice::Enrolled { device_id }
                        }
                    }
                    None => return Err(PairingError::UnknownDevice),
                }
            }
            None => KnownDevice::Unknown,
        };

        let code = PairingCode::new(request.pairing_code.clone(), stored.expires_at);
        let device_id = match pairing::decide_claim(&code, known, now) {
            ClaimDecision::Enroll => Uuid::new_v4().to_string(),
            ClaimDecision::Reconnect { device_id } => device_id.to_string(),
            ClaimDecision::Refuse(ClaimRefusal::CodeUnavailable) => {
                return Err(PairingError::CodeUnavailable)
            }
            ClaimDecision::Refuse(ClaimRefusal::RevokedDevice) => {
                return Err(PairingError::RevokedDevice)
            }
            ClaimDecision::Refuse(ClaimRefusal::UnknownDevice) => {
                return Err(PairingError::UnknownDevice)
            }
        };

        let subject = self
            .store
            .load_subject()
            .await
            .map_err(PairingError::Storage)?;
        let Some(subject) = subject else {
            return Err(PairingError::Storage(StorageFailure::new(
                "the backend has no subject yet",
            )));
        };

        let upload_token = new_secret();
        let claimed = self
            .store
            .claim_pairing_code(stored.id.clone(), now, device_id.clone())
            .await
            .map_err(PairingError::Storage)?;
        if !claimed {
            return Err(PairingError::CodeUnavailable);
        }

        self.store
            .save_device(StoredDevice {
                id: device_id.clone(),
                subject_id: subject.id.clone(),
                label: label.to_string(),
                upload_token_hash: hash_token(&upload_token),
                created_at: now,
                revoked_at: None,
            })
            .await
            .map_err(PairingError::Storage)?;

        Ok(Enrollment {
            subject_id: subject.id,
            subject_time_zone: subject.tracking_time_zone,
            device_id,
            upload_token,
        })
    }

    /// Revokes a device and reports whether it was known.
    pub async fn revoke(&self, device_id: &str, now: DateTime<Utc>) -> Result<bool, PairingError> {
        let device = self
            .store
            .load_device(device_id.to_string())
            .await
            .map_err(PairingError::Storage)?;
        let Some(device) = device else {
            return Ok(false);
        };
        if device.revoked_at.is_some() {
            return Ok(true);
        }
        self.store
            .revoke_device(device_id.to_string(), now)
            .await
            .map_err(PairingError::Storage)
    }
}

/// Generates a secret with 256 bits of entropy.
fn new_secret() -> String {
    let mut bytes = [0u8; 32];
    bytes[..16].copy_from_slice(Uuid::new_v4().as_bytes());
    bytes[16..].copy_from_slice(Uuid::new_v4().as_bytes());
    URL_SAFE_NO_PAD.encode(bytes)
}
