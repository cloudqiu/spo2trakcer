use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;

use crate::application::ports::{Readiness, ReadinessProbe};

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
        .with_state(AppState { probe })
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
