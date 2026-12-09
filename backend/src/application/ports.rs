//! Ports the application layer needs from the outside world.

use std::future::Future;
use std::pin::Pin;

use chrono::{DateTime, NaiveDate, Utc};

use spo2_tracker_domain::measurement::Measurement;

use super::ingestion::{PreparedItem, UploadReceipt};

/// A future that can be kept behind a trait object.
pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// Reports whether the service can serve its dependencies.
pub trait ReadinessProbe {
    fn probe(&self) -> impl Future<Output = Readiness> + Send + 'static;
}

/// The outcome of a readiness probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Readiness {
    Ready,
    NotReady { reason: String },
}

/// Why a port could not serve or store its data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageFailure {
    pub reason: String,
}

impl StorageFailure {
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl std::fmt::Display for StorageFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "the storage failed: {}", self.reason)
    }
}

impl std::error::Error for StorageFailure {}

/// The identity of this backend and the key it issues its certificates with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredIdentity {
    pub instance_id: String,
    pub private_key_pem: String,
    pub created_at: DateTime<Utc>,
}

/// A certificate issued for one advertised host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredCertificate {
    pub subject_host: String,
    pub instance_id: String,
    pub certificate_pem: String,
    pub issued_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

/// The operator credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredOperator {
    pub id: String,
    pub username: String,
    pub password_hash: String,
    pub updated_at: DateTime<Utc>,
}

/// A browser session of one operator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSession {
    pub id: String,
    pub operator_id: String,
    pub token_hash: String,
    pub csrf_token_hash: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
}

/// Keeps the server identity and the certificates issued for it.
pub trait IdentityStore: Send + Sync {
    fn load_identity(&self) -> BoxFuture<Result<Option<StoredIdentity>, StorageFailure>>;

    fn save_identity(&self, identity: StoredIdentity) -> BoxFuture<Result<(), StorageFailure>>;

    fn load_certificate(
        &self,
        subject_host: String,
    ) -> BoxFuture<Result<Option<StoredCertificate>, StorageFailure>>;

    fn save_certificate(
        &self,
        certificate: StoredCertificate,
    ) -> BoxFuture<Result<(), StorageFailure>>;
}

/// A pairing code the operator issued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredPairingCode {
    pub id: String,
    pub code_hash: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub claimed_at: Option<DateTime<Utc>>,
    pub claimed_device_id: Option<String>,
}

/// A device that is paired with the subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredDevice {
    pub id: String,
    pub subject_id: String,
    pub label: String,
    pub upload_token_hash: String,
    pub created_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
}

/// The subject that the devices share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSubject {
    pub id: String,
    pub tracking_time_zone: String,
    pub created_at: DateTime<Utc>,
}

/// Stores the reading batches of a device.
///
/// The whole batch is written in one transaction, so a batch either lands completely or
/// not at all, and the receipts answer for every item of it.
pub trait IngestionStore: Send + Sync {
    /// Finds the device that owns the upload credential.
    fn load_device_by_token(
        &self,
        token_hash: String,
    ) -> BoxFuture<Result<Option<StoredDevice>, StorageFailure>>;

    /// Writes the prepared batch and answers with one receipt per item.
    fn ingest(&self, items: Vec<PreparedItem>) -> BoxFuture<Result<StoredBatch, StorageFailure>>;
}

impl<T> IngestionStore for std::sync::Arc<T>
where
    T: IngestionStore + ?Sized,
{
    fn load_device_by_token(
        &self,
        token_hash: String,
    ) -> BoxFuture<Result<Option<StoredDevice>, StorageFailure>> {
        (**self).load_device_by_token(token_hash)
    }

    fn ingest(&self, items: Vec<PreparedItem>) -> BoxFuture<Result<StoredBatch, StorageFailure>> {
        (**self).ingest(items)
    }
}

/// Keeps the pairing codes, the paired devices and the subject.
pub trait DeviceStore: Send + Sync {
    fn save_pairing_code(&self, code: StoredPairingCode) -> BoxFuture<Result<(), StorageFailure>>;

    fn load_pairing_code(
        &self,
        code_hash: String,
    ) -> BoxFuture<Result<Option<StoredPairingCode>, StorageFailure>>;

    /// Uses a code once and reports whether it was still free.
    fn claim_pairing_code(
        &self,
        code_id: String,
        claimed_at: DateTime<Utc>,
        device_id: String,
    ) -> BoxFuture<Result<bool, StorageFailure>>;

    fn save_device(&self, device: StoredDevice) -> BoxFuture<Result<(), StorageFailure>>;

    fn load_device(
        &self,
        device_id: String,
    ) -> BoxFuture<Result<Option<StoredDevice>, StorageFailure>>;

    /// Revokes a device and reports whether it was still active.
    fn revoke_device(
        &self,
        device_id: String,
        revoked_at: DateTime<Utc>,
    ) -> BoxFuture<Result<bool, StorageFailure>>;

    fn load_subject(&self) -> BoxFuture<Result<Option<StoredSubject>, StorageFailure>>;

    fn save_subject(&self, subject: StoredSubject) -> BoxFuture<Result<(), StorageFailure>>;
}

impl<T> DeviceStore for std::sync::Arc<T>
where
    T: DeviceStore + ?Sized,
{
    fn save_pairing_code(&self, code: StoredPairingCode) -> BoxFuture<Result<(), StorageFailure>> {
        (**self).save_pairing_code(code)
    }

    fn load_pairing_code(
        &self,
        code_hash: String,
    ) -> BoxFuture<Result<Option<StoredPairingCode>, StorageFailure>> {
        (**self).load_pairing_code(code_hash)
    }

    fn claim_pairing_code(
        &self,
        code_id: String,
        claimed_at: DateTime<Utc>,
        device_id: String,
    ) -> BoxFuture<Result<bool, StorageFailure>> {
        (**self).claim_pairing_code(code_id, claimed_at, device_id)
    }

    fn save_device(&self, device: StoredDevice) -> BoxFuture<Result<(), StorageFailure>> {
        (**self).save_device(device)
    }

    fn load_device(
        &self,
        device_id: String,
    ) -> BoxFuture<Result<Option<StoredDevice>, StorageFailure>> {
        (**self).load_device(device_id)
    }

    fn revoke_device(
        &self,
        device_id: String,
        revoked_at: DateTime<Utc>,
    ) -> BoxFuture<Result<bool, StorageFailure>> {
        (**self).revoke_device(device_id, revoked_at)
    }

    fn load_subject(&self) -> BoxFuture<Result<Option<StoredSubject>, StorageFailure>> {
        (**self).load_subject()
    }

    fn save_subject(&self, subject: StoredSubject) -> BoxFuture<Result<(), StorageFailure>> {
        (**self).save_subject(subject)
    }
}

/// One candidate of a checkpoint.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredCandidate {
    pub device_id: String,
    pub device_label: String,
    pub reading_id: String,
    pub revision: u32,
    pub measurement: Measurement,
    /// The moment the revision was recorded.
    pub recorded_at: DateTime<Utc>,
}

/// A decision the operator made.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredDecision {
    pub id: String,
    pub checkpoint_record_id: String,
    pub reviewer_id: String,
    pub reviewer_label: String,
    pub action: String,
    pub candidate_reading_id: Option<String>,
    pub measurement: Option<Measurement>,
    pub reviewed_version: u64,
    pub decided_at: DateTime<Utc>,
}

/// What a written batch left behind.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredBatch {
    /// One receipt per item of the batch.
    pub receipts: Vec<UploadReceipt>,
    /// The checkpoints the batch touched, with the facts the store holds.
    pub checkpoints: Vec<StoredCheckpoint>,
}

/// A checkpoint as the database holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredCheckpoint {
    pub checkpoint_record_id: String,
    pub subject_id: String,
    pub tracking_date: NaiveDate,
    pub checkpoint_id: String,
    pub review_version: u64,
    pub candidates: Vec<StoredCandidate>,
    pub discarded: Vec<Measurement>,
    pub decisions: Vec<StoredDecision>,
}

/// Keeps the checkpoints of the subject and the decisions of the operator.
pub trait ReviewStore: Send + Sync {
    /// Loads the checkpoints of the subject in a range of tracking dates.
    fn list_checkpoints(
        &self,
        from: NaiveDate,
        through: NaiveDate,
    ) -> BoxFuture<Result<Vec<StoredCheckpoint>, StorageFailure>>;

    /// Loads a checkpoint with its candidates and its decisions.
    fn load_checkpoint(
        &self,
        checkpoint_record_id: String,
    ) -> BoxFuture<Result<Option<StoredCheckpoint>, StorageFailure>>;

    /// Writes a decision while the checkpoint still has the expected version.
    ///
    /// It reports whether the decision was written. A checkpoint that moved in the
    /// meantime refuses the write, so the reviewer has to load it again.
    fn save_decision(
        &self,
        decision: StoredDecision,
        expected_version: u64,
    ) -> BoxFuture<Result<bool, StorageFailure>>;
}

impl<T> ReviewStore for std::sync::Arc<T>
where
    T: ReviewStore + ?Sized,
{
    fn list_checkpoints(
        &self,
        from: NaiveDate,
        through: NaiveDate,
    ) -> BoxFuture<Result<Vec<StoredCheckpoint>, StorageFailure>> {
        (**self).list_checkpoints(from, through)
    }

    fn load_checkpoint(
        &self,
        checkpoint_record_id: String,
    ) -> BoxFuture<Result<Option<StoredCheckpoint>, StorageFailure>> {
        (**self).load_checkpoint(checkpoint_record_id)
    }

    fn save_decision(
        &self,
        decision: StoredDecision,
        expected_version: u64,
    ) -> BoxFuture<Result<bool, StorageFailure>> {
        (**self).save_decision(decision, expected_version)
    }
}

/// Keeps the operator credential and its sessions.
pub trait SessionStore: Send + Sync {
    fn load_operator(
        &self,
        username: String,
    ) -> BoxFuture<Result<Option<StoredOperator>, StorageFailure>>;

    /// Finds the operator of a session by its identity.
    fn load_operator_by_id(
        &self,
        operator_id: String,
    ) -> BoxFuture<Result<Option<StoredOperator>, StorageFailure>>;

    fn save_operator(&self, operator: StoredOperator) -> BoxFuture<Result<(), StorageFailure>>;

    fn load_session(
        &self,
        token_hash: String,
    ) -> BoxFuture<Result<Option<StoredSession>, StorageFailure>>;

    fn save_session(&self, session: StoredSession) -> BoxFuture<Result<(), StorageFailure>>;

    fn revoke_session(
        &self,
        session_id: String,
        revoked_at: DateTime<Utc>,
    ) -> BoxFuture<Result<(), StorageFailure>>;

    fn revoke_all_sessions(
        &self,
        revoked_at: DateTime<Utc>,
    ) -> BoxFuture<Result<(), StorageFailure>>;
}

/// Tells the time.
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

/// The clock of the machine.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}
