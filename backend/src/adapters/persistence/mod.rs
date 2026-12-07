//! Storage adapters.
//!
//! The SQLx repository, the migrations and the storage-backed readiness probe arrive with
//! the schema ticket. Until the service owns a database, readiness reports the service
//! itself.

use crate::application::ports::{Readiness, ReadinessProbe};

/// Reports the service ready while it depends on no storage.
#[derive(Debug, Clone, Copy, Default)]
pub struct LocalReadinessProbe;

impl ReadinessProbe for LocalReadinessProbe {
    fn probe(&self) -> Readiness {
        Readiness::Ready
    }
}
