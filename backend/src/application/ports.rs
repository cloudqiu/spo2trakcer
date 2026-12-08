//! Ports the application layer needs from the outside world.

use std::future::Future;
use std::pin::Pin;

use chrono::{DateTime, Utc};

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

/// Keeps the operator credential and its sessions.
pub trait SessionStore: Send + Sync {
    fn load_operator(
        &self,
        username: String,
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
