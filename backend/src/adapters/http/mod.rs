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
use serde::Serialize;

use crate::application::ports::{Clock, IdentityStore, Readiness, ReadinessProbe, SessionStore};

pub mod admin;
pub mod device;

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

/// What the versioned API needs from the application layer.
#[derive(Clone)]
pub struct ApiState {
    pub sessions: Arc<dyn SessionStore>,
    pub identities: Arc<dyn IdentityStore>,
    /// Whether an operator credential is configured at all.
    pub admin_enabled: bool,
    pub clock: Arc<dyn Clock>,
}

/// The problem body every failed request returns.
#[derive(Serialize)]
pub struct Problem {
    pub code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Builds a failed response in the shape the contract asks for.
pub fn problem(status: StatusCode, code: &'static str, detail: Option<String>) -> Response {
    let body = Json(Problem { code, detail });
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
