//! Backend service for the SpO₂ tracker.
//!
//! The crate keeps three layers apart. The domain layer owns the vocabulary and the rules
//! and depends on neither HTTP nor SQLx. The application layer coordinates use cases
//! through the ports it declares. The adapters implement those ports for HTTP and storage,
//! and the binary in `main.rs` wires the layers together.

pub mod adapters;
pub mod application;
pub mod config;
pub mod telemetry;

pub use spo2_tracker_domain as domain;

pub use adapters::http::{api_router, router};
pub use application::{CheckReadiness, Readiness, ReadinessProbe};
pub use config::ServerConfig;
