//! The routes a phone uses.
//!
//! The device routes authenticate every request with the credential of the paired phone.
//! The instance identity is public, because a phone compares it with the one it enrolled
//! with to recognise another instance of the same backend.

use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::adapters::http::{pairing_failure, problem, ApiState};
use crate::application::pairing::{ClaimRequest, Pairing};

/// Builds the device routes.
pub fn router(state: ApiState) -> Router {
    Router::new()
        .route("/instance", get(instance))
        .route("/pairing/claims", post(claim_pairing_code))
        .with_state(state)
}

/// What a phone sends to claim a pairing code.
#[derive(Deserialize)]
pub struct ClaimBody {
    pub pairing_code: String,
    pub device_label: String,
    /// The device the phone already holds, when it pairs again.
    #[serde(default)]
    pub device_id: Option<String>,
}

/// What a phone receives after a claim.
#[derive(Serialize)]
pub struct EnrollmentBody {
    pub subject_id: String,
    pub subject_time_zone: String,
    pub device_id: String,
    pub upload_token: String,
}

/// Claims a pairing code for a phone.
async fn claim_pairing_code(
    State(state): State<ApiState>,
    Json(request): Json<ClaimBody>,
) -> Response {
    let pairing = Pairing::new(state.devices.clone());
    let enrollment = match pairing
        .claim(
            ClaimRequest {
                pairing_code: request.pairing_code,
                device_label: request.device_label,
                device_id: request.device_id,
            },
            state.clock.now(),
        )
        .await
    {
        Ok(enrollment) => enrollment,
        Err(failure) => return pairing_failure(failure),
    };

    let body = Json(EnrollmentBody {
        subject_id: enrollment.subject_id,
        subject_time_zone: enrollment.subject_time_zone,
        device_id: enrollment.device_id,
        upload_token: enrollment.upload_token,
    });
    let mut response = (StatusCode::CREATED, body).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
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
