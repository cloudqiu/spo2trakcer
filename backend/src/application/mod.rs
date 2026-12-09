//! Use cases and the ports they need.
//!
//! Application code coordinates the domain through ports it declares itself. Adapters
//! implement those ports, so this layer never mentions HTTP or SQLx.

pub mod auth;
pub mod checkpoints;
pub mod ingestion;
pub mod pairing;
pub mod ports;
pub mod readiness;
pub mod review;
pub mod trends;

pub use ports::{Readiness, ReadinessProbe};
pub use readiness::CheckReadiness;
