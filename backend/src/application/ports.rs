//! Ports the application layer needs from the outside world.

use std::future::Future;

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
