//! The routes a phone uses.
//!
//! The device routes authenticate every request with the credential of the paired phone.
//! The instance identity is public, because a phone compares it with the one it enrolled
//! with to recognise another instance of the same backend.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;

use crate::adapters::http::{problem, ApiState};

/// Builds the device routes.
pub fn router(state: ApiState) -> Router {
    Router::new()
        .route("/instance", get(instance))
        .with_state(state)
}

/// The identity of this backend.
#[derive(Serialize)]
pub struct InstanceInfo {
    pub instance_id: String,
}

async fn instance(State(state): State<ApiState>) -> Response {
    match state.identities.load_identity().await {
        Ok(Some(identity)) => Json(InstanceInfo {
            instance_id: identity.instance_id,
        })
        .into_response(),
        Ok(None) => problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            Some("the backend has no identity yet".to_string()),
        ),
        Err(failure) => problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            Some(failure.reason),
        ),
    }
}
