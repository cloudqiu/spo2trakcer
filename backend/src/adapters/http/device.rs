//! The routes a phone uses.
//!
//! The device routes authenticate every request with the credential of the paired phone.
//! The instance identity is public, because a phone compares it with the one it enrolled
//! with to recognise another instance of the same backend.

use axum::extract::rejection::JsonRejection;
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::adapters::http::{pairing_failure, problem, ApiState};
use crate::application::ingestion::{
    CheckpointState, Ingestion, IngestionError, ItemError, MeasurementRequest, ReceiptStatus,
    RevisionRequest, UploadReceipt,
};
use crate::application::pairing::{ClaimRequest, Pairing};
use spo2_tracker_domain::checkpoint::CheckpointId;

/// Builds the device routes.
pub fn router(state: ApiState) -> Router {
    Router::new()
        .route("/instance", get(instance))
        .route("/pairing/claims", post(claim_pairing_code))
        .route("/reading-batches", post(upload_readings))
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

/// The body of a batch of reading revisions.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchBody {
    pub readings: Vec<RevisionBody>,
}

/// One reading revision of a batch.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RevisionBody {
    pub reading_id: Uuid,
    pub revision: u32,
    pub tracking_date: NaiveDate,
    pub checkpoint_id: CheckpointCode,
    pub measurement: MeasurementBody,
}

/// The values of one measurement.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasurementBody {
    pub spo2_percent: f64,
    pub heart_rate_bpm: i64,
    pub measured_at: DateTime<Utc>,
    pub entered_time_zone: String,
    pub entered_offset_minutes: i32,
}

/// The slot of a checkpoint.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckpointCode {
    MorningQuiet,
    Lunchtime,
    Movement,
    SleepTime,
}

impl From<CheckpointCode> for CheckpointId {
    fn from(code: CheckpointCode) -> Self {
        match code {
            CheckpointCode::MorningQuiet => CheckpointId::MorningQuiet,
            CheckpointCode::Lunchtime => CheckpointId::Lunchtime,
            CheckpointCode::Movement => CheckpointId::Movement,
            CheckpointCode::SleepTime => CheckpointId::SleepTime,
        }
    }
}

/// The answer of an upload.
#[derive(Serialize)]
pub struct UploadResultBody {
    pub receipts: Vec<ReceiptBody>,
    /// The checkpoints the batch touched and the outcome they have now.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub checkpoints: Vec<CheckpointStateBody>,
}

/// The state of one checkpoint after the batch was written.
#[derive(Serialize)]
pub struct CheckpointStateBody {
    pub checkpoint_record_id: Uuid,
    pub tracking_date: NaiveDate,
    pub checkpoint_id: &'static str,
    pub status: &'static str,
}

/// The receipt of one revision.
#[derive(Serialize)]
pub struct ReceiptBody {
    pub reading_id: Uuid,
    pub revision: u32,
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ReceiptErrorBody>,
}

/// The reason a revision was refused.
#[derive(Serialize)]
pub struct ReceiptErrorBody {
    pub code: &'static str,
    pub detail: String,
}

/// Uploads the reading revisions of a paired phone.
///
/// The credential of the phone only covers the ingestion, so this route is the only one
/// it can reach.
async fn upload_readings(
    State(state): State<ApiState>,
    headers: axum::http::HeaderMap,
    body: Result<Json<BatchBody>, JsonRejection>,
) -> Response {
    let batch = match body {
        Ok(Json(batch)) => batch,
        Err(rejection) => {
            if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
                return problem(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "batch_too_large",
                    Some("the batch is larger than the service accepts".to_string()),
                );
            }
            return problem(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                Some(rejection.body_text()),
            );
        }
    };

    let Some(token) = bearer_token(&headers) else {
        return problem(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            Some("the upload credential is missing".to_string()),
        );
    };

    let readings = batch
        .readings
        .into_iter()
        .map(|reading| RevisionRequest {
            reading_id: reading.reading_id,
            revision: reading.revision,
            tracking_date: reading.tracking_date,
            checkpoint_id: reading.checkpoint_id.into(),
            measurement: MeasurementRequest {
                spo2_percent: reading.measurement.spo2_percent,
                heart_rate_bpm: reading.measurement.heart_rate_bpm,
                measured_at: reading.measurement.measured_at,
                entered_time_zone: reading.measurement.entered_time_zone,
                entered_offset_minutes: reading.measurement.entered_offset_minutes,
            },
        })
        .collect();

    let ingestion = Ingestion::new(state.ingestion.clone());
    let items = match ingestion.prepare(&token, readings).await {
        Ok(items) => items,
        Err(IngestionError::InvalidRequest(detail)) => {
            return problem(StatusCode::BAD_REQUEST, "invalid_request", Some(detail))
        }
        Err(IngestionError::TooLarge) => {
            return problem(
                StatusCode::PAYLOAD_TOO_LARGE,
                "batch_too_large",
                Some("the batch carries more revisions than the service accepts".to_string()),
            )
        }
        Err(IngestionError::Unauthorized(detail)) => {
            return problem(StatusCode::UNAUTHORIZED, "unauthorized", Some(detail))
        }
        Err(IngestionError::Storage(failure)) => {
            return problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "temporarily_unavailable",
                Some(failure.reason),
            )
        }
    };

    let result = match ingestion.ingest(items).await {
        Ok(result) => result,
        Err(failure) => {
            return problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "temporarily_unavailable",
                Some(failure.to_string()),
            )
        }
    };

    let body = Json(UploadResultBody {
        receipts: result.receipts.iter().map(receipt_body).collect(),
        checkpoints: result.checkpoints.iter().map(checkpoint_body).collect(),
    });
    let mut response = (StatusCode::OK, body).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

/// Turns a receipt into the body of the contract.
fn receipt_body(receipt: &UploadReceipt) -> ReceiptBody {
    let status = match receipt.status {
        ReceiptStatus::Stored => "stored",
        ReceiptStatus::Duplicate => "duplicate",
        ReceiptStatus::Superseded => "superseded",
        ReceiptStatus::Rejected(_) => "rejected",
    };
    let error = match receipt.status {
        ReceiptStatus::Rejected(error) => Some(ReceiptErrorBody {
            code: match error {
                ItemError::RevisionPayloadMismatch => "revision_payload_mismatch",
                ItemError::ReadingCheckpointMismatch => "reading_checkpoint_mismatch",
                ItemError::InvalidMeasurement => "invalid_measurement",
            },
            detail: match error {
                ItemError::RevisionPayloadMismatch => {
                    "the revision key was used before with other values".to_string()
                }
                ItemError::ReadingCheckpointMismatch => {
                    "the reading belongs to another checkpoint".to_string()
                }
                ItemError::InvalidMeasurement => "the measurement is not usable".to_string(),
            },
        }),
        _ => None,
    };

    ReceiptBody {
        reading_id: receipt.reading_id,
        revision: receipt.revision,
        status,
        error,
    }
}

/// Turns the state of a checkpoint into the body of the contract.
fn checkpoint_body(state: &CheckpointState) -> CheckpointStateBody {
    CheckpointStateBody {
        checkpoint_record_id: state.checkpoint_record_id,
        tracking_date: state.tracking_date,
        checkpoint_id: state.checkpoint_id.code(),
        status: state.status.as_str(),
    }
}

/// Reads the upload credential out of the request.
fn bearer_token(headers: &axum::http::HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = value.strip_prefix("Bearer ")?;
    let token = token.trim();
    if token.is_empty() {
        return None;
    }
    Some(token.to_string())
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
