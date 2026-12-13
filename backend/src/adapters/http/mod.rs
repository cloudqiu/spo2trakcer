//! The HTTP adapter.
//!
//! The versioned API keeps the operator routes and the device routes apart. The operator
//! routes live under `/admin` and are guarded by a browser session, while the device
//! routes authenticate every request with the credential of the paired phone.

use std::sync::Arc;

use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use spo2_tracker_domain::measurement::Measurement;

use crate::application::pairing::PairingError;
use crate::application::ports::{
    Clock, DeviceStore, IdentityStore, IngestionStore, Readiness, ReadinessProbe, ReviewStore,
    SessionStore,
};

pub mod admin;
pub mod dashboard;
pub mod device;
pub mod text;

/// Builds the router for the service's operational endpoints.
///
/// The versioned business routes are added under `/api/v1` by the tickets that implement
/// them; this scaffold exposes health and readiness only.
pub fn router<P>(probe: P) -> Router
where
    P: ReadinessProbe + Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
        .fallback(unknown_path)
        .with_state(AppState { probe })
}

/// Builds the router for the versioned API.
pub fn api_router(state: ApiState) -> Router {
    Router::new()
        .nest("/admin", admin::router(state.clone()))
        .merge(device::router(state))
        .fallback(unknown_path)
}

/// The title of a problem.
///
/// The titles of the known problems are written down, so the dashboard can show them
/// without knowing the codes.
fn title_of(code: &str) -> String {
    match code {
        "invalid_request" => "Invalid request".to_string(),
        "unauthorized" => "Unauthorized".to_string(),
        "forbidden" => "Forbidden".to_string(),
        "not_found" => "Not found".to_string(),
        "pairing_code_unavailable" => "Pairing code unavailable".to_string(),
        "stale_review" => "Checkpoint changed".to_string(),
        "checkpoint_not_in_review" => "Checkpoint is not in review".to_string(),
        "batch_too_large" => "Batch too large".to_string(),
        "temporarily_unavailable" => "Service unavailable".to_string(),
        other => {
            let mut title = String::new();
            for word in other.split('_') {
                if !title.is_empty() {
                    title.push(' ');
                }
                let mut characters = word.chars();
                if let Some(first) = characters.next() {
                    title.extend(first.to_uppercase());
                    title.push_str(characters.as_str());
                }
            }
            title
        }
    }
}

/// The values of a measurement, in the vocabulary of the contract.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MeasurementBody {
    pub spo2_percent: f64,
    pub heart_rate_bpm: i64,
    pub measured_at: DateTime<Utc>,
    pub entered_time_zone: String,
    pub entered_offset_minutes: i32,
}

impl From<&MeasurementBody> for crate::application::ingestion::MeasurementRequest {
    fn from(body: &MeasurementBody) -> Self {
        Self {
            spo2_percent: body.spo2_percent,
            heart_rate_bpm: body.heart_rate_bpm,
            measured_at: body.measured_at,
            entered_time_zone: body.entered_time_zone.clone(),
            entered_offset_minutes: body.entered_offset_minutes,
        }
    }
}

impl From<&Measurement> for MeasurementBody {
    fn from(measurement: &Measurement) -> Self {
        Self {
            spo2_percent: measurement.spo2().percent(),
            heart_rate_bpm: measurement.heart_rate().beats_per_minute() as i64,
            measured_at: measurement.measured_at(),
            entered_time_zone: measurement.entered_zone().name().to_string(),
            entered_offset_minutes: measurement.entered_offset_minutes(),
        }
    }
}

/// What the versioned API needs from the application layer.
#[derive(Clone)]
pub struct ApiState {
    pub sessions: Arc<dyn SessionStore>,
    pub identities: Arc<dyn IdentityStore>,
    pub devices: Arc<dyn DeviceStore>,
    pub ingestion: Arc<dyn IngestionStore>,
    pub review: Arc<dyn ReviewStore>,
    /// The base URL the phones and the dashboard are told to reach.
    pub endpoint: String,
    /// The fingerprint of the public key of the backend.
    pub server_key_sha256: String,
    /// Whether an operator credential is configured at all.
    pub admin_enabled: bool,
    pub clock: Arc<dyn Clock>,
}

/// Answers for a failure of the pairing use cases.
pub fn pairing_failure(failure: PairingError) -> Response {
    match failure {
        PairingError::CodeUnavailable => problem(
            StatusCode::CONFLICT,
            "pairing_code_unavailable",
            Some("the pairing code was already claimed or it expired".to_string()),
        ),
        PairingError::UnknownDevice => problem(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            Some("the device is unknown".to_string()),
        ),
        PairingError::RevokedDevice => problem(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            Some("the device was revoked".to_string()),
        ),
        PairingError::InvalidRequest(detail) => {
            problem(StatusCode::BAD_REQUEST, "invalid_request", Some(detail))
        }
        PairingError::Storage(failure) => problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            Some(failure.reason),
        ),
    }
}

/// The problem body every failed request returns.
#[derive(Serialize)]
pub struct Problem {
    /// The kind of the problem, as a URI.
    pub r#type: String,
    /// A short title for the problem.
    pub title: String,
    /// The status of the answer.
    pub status: u16,
    pub code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Builds a failed response in the shape the contract asks for.
pub fn problem(status: StatusCode, code: &'static str, detail: Option<String>) -> Response {
    let body = Json(Problem {
        r#type: format!("urn:spo2tracker:problem:{}", code.replace('_', "-")),
        title: title_of(code),
        status: status.as_u16(),
        code,
        detail,
    });
    let mut response = (status, body).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        "application/problem+json".parse().unwrap(),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

#[derive(Clone)]
struct AppState<P> {
    probe: P,
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
}

#[derive(Serialize)]
struct ReadinessResponse {
    status: &'static str,
    reason: Option<String>,
}

/// Answers for a path that has no route.
///
/// The fallback keeps the shape of the contract, and its presence tells the router that
/// the fallbacks of the nested scopes belong to it.
async fn unknown_path() -> Response {
    problem(
        StatusCode::NOT_FOUND,
        "not_found",
        Some("the route is unknown".to_string()),
    )
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

async fn ready<P>(State(state): State<AppState<P>>) -> (StatusCode, Json<ReadinessResponse>)
where
    P: ReadinessProbe + Clone + Send + Sync + 'static,
{
    match state.probe.probe().await {
        Readiness::Ready => (
            StatusCode::OK,
            Json(ReadinessResponse {
                status: "ready",
                reason: None,
            }),
        ),
        Readiness::NotReady { reason } => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(ReadinessResponse {
                status: "not_ready",
                reason: Some(reason),
            }),
        ),
    }
}
