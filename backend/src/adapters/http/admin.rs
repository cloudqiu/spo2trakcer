//! The operator routes of the dashboard.
//!
//! Every route under `/admin` needs a browser session, and every write needs the
//! session-bound write token as well, so a page that is not the dashboard cannot act for
//! the operator. A path that has no route yet answers like a refused session, so an
//! unauthenticated client cannot learn which operator routes exist.

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::{NaiveDate, SecondsFormat};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::adapters::http::{pairing_failure, problem, ApiState, MeasurementBody};
use crate::application::auth;
use crate::application::pairing::Pairing;
use crate::application::ports::StoredSession;
use crate::application::review::{
    parse_version_token, CheckpointView, Review, ReviewError, Reviewer, SelectionRequest,
    SelectionView,
};
use crate::application::trends::{TrendError, Trends};
use spo2_tracker_domain::checkpoint::CheckpointId;
use spo2_tracker_domain::reconciliation::{AcceptedSource, CheckpointOutcome};

/// The name of the cookie that carries the session.
pub const SESSION_COOKIE: &str = "tracker_session";

/// The name of the header that carries the write token.
pub const CSRF_HEADER: &str = "x-csrf-token";

/// The session of an operator.
#[derive(Clone, Debug)]
pub struct AdminSession {
    pub id: String,
    /// The operator the session belongs to.
    pub operator_id: String,
    pub csrf_token_hash: String,
    /// The token a form of the dashboard carries.
    pub form_token: String,
    pub expires_at: chrono::DateTime<chrono::Utc>,
}

/// Builds the operator routes.
pub fn router(state: ApiState) -> Router {
    Router::new()
        .route("/sessions", post(sign_in))
        .route("/session", delete(sign_out))
        .route("/pairing-codes", post(issue_pairing_code))
        .route("/devices/{device_id}", delete(revoke_device))
        .route("/conflicts", get(list_conflicts))
        .route("/trends", get(load_trends))
        .route("/checkpoints/{checkpoint_record_id}", get(load_checkpoint))
        .route(
            "/checkpoints/{checkpoint_record_id}/decisions",
            post(review_checkpoint),
        )
        .fallback(unknown_path)
        .with_state(state)
}

/// The body the dashboard sends to sign in.
#[derive(Deserialize)]
pub struct SignInRequest {
    pub username: String,
    pub password: String,
}

/// The body the dashboard receives after signing in.
#[derive(Serialize)]
pub struct SessionResponse {
    /// The write token the dashboard sends with every write.
    pub csrf_token: String,
    pub expires_at: String,
}

async fn sign_in(State(state): State<ApiState>, Json(request): Json<SignInRequest>) -> Response {
    if !state.admin_enabled {
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            Some("the dashboard has no operator credential".to_string()),
        );
    }

    let operator = match state.sessions.load_operator(request.username.clone()).await {
        Ok(Some(operator)) => operator,
        Ok(None) => {
            return problem(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                Some("the operator is unknown".to_string()),
            )
        }
        Err(failure) => {
            return problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "temporarily_unavailable",
                Some(failure.reason),
            )
        }
    };

    if !auth::verify_password(&operator.password_hash, &request.password) {
        return problem(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            Some("the password is wrong".to_string()),
        );
    }

    let started = match start_session(&state, operator.id.clone()).await {
        Ok(started) => started,
        Err(refusal) => return refusal,
    };

    let body = Json(SessionResponse {
        csrf_token: started.write_token,
        expires_at: started
            .expires_at
            .to_rfc3339_opts(SecondsFormat::Millis, true),
    });
    let mut response = (StatusCode::OK, body).into_response();
    response
        .headers_mut()
        .insert(header::SET_COOKIE, started.cookie.parse().unwrap());
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

/// A session that was just started.
pub struct StartedSession {
    /// The cookie that carries the session.
    pub cookie: String,
    /// The token the operator sends with every write over the versioned API.
    pub write_token: String,
    /// The moment the session ends.
    pub expires_at: chrono::DateTime<chrono::Utc>,
}

/// Starts a session for the operator.
///
/// The session token stays in the cookie and only its hash reaches the database, and the
/// write token is only handed to the caller, so the database holds no usable credential.
pub async fn start_session(
    state: &ApiState,
    operator_id: String,
) -> Result<StartedSession, Response> {
    let now = state.clock.now();
    let token = auth::new_token();
    let write_token = auth::new_token();
    let expires_at = auth::expires_at(now);
    let session = StoredSession {
        id: uuid::Uuid::new_v4().to_string(),
        operator_id,
        token_hash: auth::hash_token(&token),
        csrf_token_hash: auth::hash_token(&write_token),
        created_at: now,
        expires_at,
        revoked_at: None,
    };

    if let Err(failure) = state.sessions.save_session(session).await {
        return Err(problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            Some(failure.reason),
        ));
    }

    Ok(StartedSession {
        cookie: session_cookie(&token),
        write_token,
        expires_at,
    })
}

async fn sign_out(State(state): State<ApiState>, headers: HeaderMap, method: Method) -> Response {
    let session = match require_session(&state, &headers, &method).await {
        Ok(session) => session,
        Err(refusal) => return refusal,
    };

    if let Err(failure) = state
        .sessions
        .revoke_session(session.id.clone(), state.clock.now())
        .await
    {
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            Some(failure.reason),
        );
    }

    let mut response = StatusCode::NO_CONTENT.into_response();
    response
        .headers_mut()
        .insert(header::SET_COOKIE, cleared_cookie().parse().unwrap());
    response
}

/// The pairing payload the dashboard renders as a QR code.
#[derive(Serialize)]
pub struct PairingQrBody {
    pub version: u8,
    pub endpoint: String,
    pub server_key_sha256: String,
    pub pairing_code: String,
    pub expires_at: String,
}

/// Issues a short-lived pairing code for the dashboard.
async fn issue_pairing_code(
    State(state): State<ApiState>,
    headers: HeaderMap,
    method: Method,
) -> Response {
    if let Err(refusal) = require_session(&state, &headers, &method).await {
        return refusal;
    }

    let pairing = Pairing::new(state.devices.clone());
    let qr = match pairing
        .issue_code(
            state.endpoint.clone(),
            state.server_key_sha256.clone(),
            state.clock.now(),
        )
        .await
    {
        Ok(qr) => qr,
        Err(failure) => return pairing_failure(failure),
    };

    let body = Json(PairingQrBody {
        version: qr.version(),
        endpoint: qr.endpoint().to_string(),
        server_key_sha256: qr.server_key_sha256().to_string(),
        pairing_code: qr.pairing_code().to_string(),
        expires_at: qr.expires_at().to_rfc3339_opts(SecondsFormat::Millis, true),
    });
    let mut response = (StatusCode::CREATED, body).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

/// Revokes the credential of a device and keeps its history.
async fn revoke_device(
    State(state): State<ApiState>,
    Path(device_id): Path<String>,
    headers: HeaderMap,
    method: Method,
) -> Response {
    if let Err(refusal) = require_session(&state, &headers, &method).await {
        return refusal;
    }

    let pairing = Pairing::new(state.devices.clone());
    match pairing.revoke(&device_id, state.clock.now()).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => problem(
            StatusCode::NOT_FOUND,
            "not_found",
            Some("the device is unknown".to_string()),
        ),
        Err(failure) => pairing_failure(failure),
    }
}

/// The range of tracking dates the dashboard asks about.
#[derive(Deserialize)]
pub struct RangeQuery {
    pub from: NaiveDate,
    pub through: NaiveDate,
}

/// The range and the checkpoint the trend route asks about.
#[derive(Deserialize)]
pub struct TrendQuery {
    pub from: NaiveDate,
    pub through: NaiveDate,
    pub checkpoint_id: String,
}

/// The outcome of one day of one checkpoint.
#[derive(Serialize)]
pub struct TrendDayBody {
    pub tracking_date: NaiveDate,
    pub outcome: OutcomeBody,
}

/// The outcomes of one checkpoint over a range of tracking dates.
#[derive(Serialize)]
pub struct TrendSeriesBody {
    pub checkpoint_id: &'static str,
    pub days: Vec<TrendDayBody>,
}

/// The list of the checkpoints that wait for a decision.
#[derive(Serialize)]
pub struct ConflictListBody {
    pub conflicts: Vec<ConflictSummaryBody>,
}

/// One checkpoint that waits for a decision.
#[derive(Serialize)]
pub struct ConflictSummaryBody {
    pub checkpoint_record_id: Uuid,
    pub tracking_date: NaiveDate,
    pub checkpoint_id: &'static str,
    pub candidate_count: usize,
}

/// The state of a checkpoint.
#[derive(Serialize)]
pub struct CheckpointViewBody {
    pub checkpoint_record_id: Uuid,
    pub tracking_date: NaiveDate,
    pub checkpoint_id: &'static str,
    pub review_version: String,
    pub candidates: Vec<CandidateBody>,
    pub outcome: OutcomeBody,
    pub decisions: Vec<DecisionBody>,
}

/// One candidate of a checkpoint.
#[derive(Serialize)]
pub struct CandidateBody {
    pub candidate_id: Uuid,
    pub device_id: Uuid,
    pub device_label: String,
    pub reading_id: Uuid,
    pub revision: u32,
    pub measurement: MeasurementBody,
}

/// The outcome of a checkpoint.
#[derive(Serialize)]
pub struct OutcomeBody {
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measurement: Option<MeasurementBody>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<&'static str>,
}

/// One decision of the operator.
#[derive(Serialize)]
pub struct DecisionBody {
    pub decision_id: Uuid,
    pub decided_at: String,
    pub reviewer_label: String,
    pub reviewed_version: String,
    pub selection: SelectionBody,
}

/// The choice of a decision.
#[derive(Serialize)]
pub struct SelectionBody {
    pub action: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidate_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measurement: Option<MeasurementBody>,
}

/// The body of a review request.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewRequestBody {
    pub expected_review_version: String,
    pub selection: SelectionRequestBody,
}

/// The choice the reviewer makes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectionRequestBody {
    pub action: String,
    #[serde(default)]
    pub candidate_id: Option<Uuid>,
    #[serde(default)]
    pub measurement: Option<MeasurementBody>,
}

/// Lists the checkpoints that wait for a decision.
async fn list_conflicts(
    State(state): State<ApiState>,
    headers: HeaderMap,
    method: Method,
    query: Result<Query<RangeQuery>, QueryRejection>,
) -> Response {
    if let Err(refusal) = require_session(&state, &headers, &method).await {
        return refusal;
    }

    let range = match query {
        Ok(Query(range)) => range,
        Err(rejection) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                Some(rejection.body_text()),
            )
        }
    };

    let review = Review::new(state.review.clone());
    let conflicts = match review.list_conflicts(range.from, range.through).await {
        Ok(conflicts) => conflicts,
        Err(failure) => return review_failure(failure),
    };

    let body = Json(ConflictListBody {
        conflicts: conflicts
            .into_iter()
            .map(|conflict| ConflictSummaryBody {
                checkpoint_record_id: conflict.checkpoint_record_id,
                tracking_date: conflict.tracking_date,
                checkpoint_id: conflict.checkpoint_id.code(),
                candidate_count: conflict.candidate_count,
            })
            .collect(),
    });
    let mut response = body.into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

/// Loads the outcome of one checkpoint for every day of a range.
///
/// The route asks about one checkpoint, so every day of the range answers with the
/// outcome of that checkpoint. A day without a reading is a day of its own, so the
/// caller can tell a gap from a day the range did not cover.
async fn load_trends(
    State(state): State<ApiState>,
    headers: HeaderMap,
    method: Method,
    query: Result<Query<TrendQuery>, QueryRejection>,
) -> Response {
    if let Err(refusal) = require_session(&state, &headers, &method).await {
        return refusal;
    }

    let query = match query {
        Ok(Query(query)) => query,
        Err(rejection) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                Some(rejection.body_text()),
            )
        }
    };

    let Some(checkpoint) = CheckpointId::from_code(&query.checkpoint_id) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            Some("the checkpoint is unknown".to_string()),
        );
    };

    let trends = Trends::new(state.review.clone());
    let points = match trends
        .query(query.from, query.through, Some(checkpoint))
        .await
    {
        Ok(points) => points,
        Err(failure) => return trend_failure(failure),
    };

    let body = Json(TrendSeriesBody {
        checkpoint_id: checkpoint.code(),
        days: points
            .iter()
            .map(|point| TrendDayBody {
                tracking_date: point.tracking_date,
                outcome: outcome_body(&point.outcome),
            })
            .collect(),
    });
    let mut response = body.into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

/// Loads the state of a checkpoint.
async fn load_checkpoint(
    State(state): State<ApiState>,
    Path(checkpoint_record_id): Path<String>,
    headers: HeaderMap,
    method: Method,
) -> Response {
    if let Err(refusal) = require_session(&state, &headers, &method).await {
        return refusal;
    }

    let record_id = match Uuid::parse_str(&checkpoint_record_id) {
        Ok(record_id) => record_id,
        Err(_) => {
            return problem(
                StatusCode::NOT_FOUND,
                "not_found",
                Some("the checkpoint is unknown".to_string()),
            )
        }
    };

    let review = Review::new(state.review.clone());
    match review.load_checkpoint(record_id).await {
        Ok(view) => {
            let mut response = Json(checkpoint_body(&view)).into_response();
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
            response
        }
        Err(failure) => review_failure(failure),
    }
}

/// Records the decision of the operator.
///
/// The decision names the version the reviewer loaded, so a decision that lost the race
/// with another decision or with a new upload is refused instead of overwriting it.
async fn review_checkpoint(
    State(state): State<ApiState>,
    Path(checkpoint_record_id): Path<String>,
    headers: HeaderMap,
    method: Method,
    body: Result<Json<ReviewRequestBody>, JsonRejection>,
) -> Response {
    let session = match require_session(&state, &headers, &method).await {
        Ok(session) => session,
        Err(refusal) => return refusal,
    };

    let request = match body {
        Ok(Json(request)) => request,
        Err(rejection) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                Some(rejection.body_text()),
            )
        }
    };

    let record_id = match Uuid::parse_str(&checkpoint_record_id) {
        Ok(record_id) => record_id,
        Err(_) => {
            return problem(
                StatusCode::NOT_FOUND,
                "not_found",
                Some("the checkpoint is unknown".to_string()),
            )
        }
    };

    let expected_version = match parse_version_token(&request.expected_review_version) {
        Some(version) => version,
        None => {
            return problem(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                Some("the review version is unknown".to_string()),
            )
        }
    };

    let selection = match selection_of(request.selection) {
        Ok(selection) => selection,
        Err(detail) => return problem(StatusCode::BAD_REQUEST, "invalid_request", Some(detail)),
    };

    let operator = match state
        .sessions
        .load_operator_by_id(session.operator_id.clone())
        .await
    {
        Ok(Some(operator)) => operator,
        Ok(None) => {
            return problem(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                Some("the operator is unknown".to_string()),
            )
        }
        Err(failure) => {
            return problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "temporarily_unavailable",
                Some(failure.reason),
            )
        }
    };

    let review = Review::new(state.review.clone());
    let reviewer = Reviewer {
        id: operator.id,
        label: operator.username,
    };

    match review
        .decide(
            record_id,
            expected_version,
            selection,
            reviewer,
            state.clock.now(),
        )
        .await
    {
        Ok(view) => {
            let mut response = (StatusCode::CREATED, Json(checkpoint_body(&view))).into_response();
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
            response
        }
        Err(failure) => review_failure(failure),
    }
}

/// The choice the reviewer makes, checked against the contract.
fn selection_of(request: SelectionRequestBody) -> Result<SelectionRequest, String> {
    match request.action.as_str() {
        "keep_candidate" => {
            let Some(candidate_id) = request.candidate_id else {
                return Err("the kept candidate is missing".to_string());
            };
            if request.measurement.is_some() {
                return Err("a kept candidate carries no measurement".to_string());
            }
            Ok(SelectionRequest::KeepCandidate { candidate_id })
        }
        "discard_all" => {
            if request.candidate_id.is_some() || request.measurement.is_some() {
                return Err("a discard carries no candidate".to_string());
            }
            Ok(SelectionRequest::DiscardAll)
        }
        "enter_replacement" => {
            let Some(measurement) = request.measurement else {
                return Err("the replacement measurement is missing".to_string());
            };
            if request.candidate_id.is_some() {
                return Err("a replacement carries no candidate".to_string());
            }
            Ok(SelectionRequest::EnterReplacement {
                measurement: (&measurement).into(),
            })
        }
        action => Err(format!("the action is unknown: {action}")),
    }
}

/// The state of a checkpoint, in the vocabulary of the contract.
fn checkpoint_body(view: &CheckpointView) -> CheckpointViewBody {
    CheckpointViewBody {
        checkpoint_record_id: view.checkpoint_record_id,
        tracking_date: view.tracking_date,
        checkpoint_id: view.checkpoint_id.code(),
        review_version: view.review_version.clone(),
        candidates: view
            .candidates
            .iter()
            .map(|candidate| CandidateBody {
                candidate_id: candidate.candidate_id,
                device_id: candidate.device_id,
                device_label: candidate.device_label.clone(),
                reading_id: candidate.reading_id,
                revision: candidate.revision,
                measurement: (&candidate.measurement).into(),
            })
            .collect(),
        outcome: OutcomeBody {
            status: view.outcome.status.as_str(),
            measurement: view.outcome.measurement.as_ref().map(MeasurementBody::from),
            source: view.outcome.source.map(source_of),
        },
        decisions: view
            .decisions
            .iter()
            .map(|decision| DecisionBody {
                decision_id: decision.decision_id,
                decided_at: decision
                    .decided_at
                    .to_rfc3339_opts(SecondsFormat::Millis, true),
                reviewer_label: decision.reviewer_label.clone(),
                reviewed_version: decision.reviewed_version.clone(),
                selection: selection_body(&decision.selection),
            })
            .collect(),
    }
}

/// The choice of a decision, in the vocabulary of the contract.
fn selection_body(selection: &SelectionView) -> SelectionBody {
    match selection {
        SelectionView::KeepCandidate { candidate_id } => SelectionBody {
            action: "keep_candidate",
            candidate_id: Some(*candidate_id),
            measurement: None,
        },
        SelectionView::DiscardAll => SelectionBody {
            action: "discard_all",
            candidate_id: None,
            measurement: None,
        },
        SelectionView::EnterReplacement { measurement } => SelectionBody {
            action: "enter_replacement",
            candidate_id: None,
            measurement: Some(measurement.into()),
        },
    }
}

/// The outcome of a checkpoint, in the vocabulary of the contract.
///
/// The outcome carries its measurement and its source only when it is accepted, so a
/// gap cannot be mistaken for a reading.
fn outcome_body(outcome: &CheckpointOutcome) -> OutcomeBody {
    OutcomeBody {
        status: outcome.status().as_str(),
        measurement: outcome.accepted_measurement().map(MeasurementBody::from),
        source: match outcome {
            CheckpointOutcome::Accepted(accepted) => Some(source_of(accepted.source())),
            _ => None,
        },
    }
}

/// The source of an accepted reading.
fn source_of(source: AcceptedSource) -> &'static str {
    match source {
        AcceptedSource::Device => "device",
        AcceptedSource::Manual => "manual",
    }
}

/// Answers for a failure of the review use cases.
fn review_failure(failure: ReviewError) -> Response {
    match failure {
        ReviewError::InvalidRequest(detail) => {
            problem(StatusCode::BAD_REQUEST, "invalid_request", Some(detail))
        }
        ReviewError::NotFound => problem(
            StatusCode::NOT_FOUND,
            "not_found",
            Some("the checkpoint is unknown".to_string()),
        ),
        ReviewError::Stale => problem(
            StatusCode::CONFLICT,
            "stale_review",
            Some("Reload the checkpoint before submitting your decision.".to_string()),
        ),
        ReviewError::NotInReview => problem(
            StatusCode::CONFLICT,
            "checkpoint_not_in_review",
            Some("The checkpoint is not awaiting review.".to_string()),
        ),
        ReviewError::Storage(failure) => problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            Some(failure.reason),
        ),
    }
}

/// Answers for a failure of the trend use cases.
fn trend_failure(failure: TrendError) -> Response {
    match failure {
        TrendError::InvalidRequest(detail) => {
            problem(StatusCode::BAD_REQUEST, "invalid_request", Some(detail))
        }
        TrendError::Storage(failure) => problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            Some(failure.reason),
        ),
    }
}

/// Answers for an operator path that has no route.
///
/// The path stays hidden from a client without a session, so the dashboard cannot be
/// mapped from the outside.
async fn unknown_path(
    State(state): State<ApiState>,
    headers: HeaderMap,
    method: Method,
) -> Response {
    match require_session(&state, &headers, &method).await {
        Ok(_) => problem(
            StatusCode::NOT_FOUND,
            "not_found",
            Some("the operator route is unknown".to_string()),
        ),
        Err(refusal) => refusal,
    }
}

/// Finds the session of a request, or the reason the request is refused.
///
/// Every operator route starts with this call, so a route cannot be added without the
/// session check.
pub async fn require_session(
    state: &ApiState,
    headers: &HeaderMap,
    method: &Method,
) -> Result<AdminSession, Response> {
    let session = session_of(state, headers).await?;

    if is_write(method) {
        let presented = headers
            .get(CSRF_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let allowed = match presented {
            Some(presented) => auth::matches_secret(&session.csrf_token_hash, &presented),
            None => false,
        };
        if !allowed {
            return Err(problem(
                StatusCode::FORBIDDEN,
                "forbidden",
                Some("the write token does not belong to the session".to_string()),
            ));
        }
    }

    Ok(session)
}

/// Finds the session of a request and checks the token a form carries.
///
/// A form cannot carry a header, so the pages of the dashboard put the token of the
/// session into a hidden field. The token is derived from the session token, so the
/// server can render it into the page and still keep only hashes in the database.
pub async fn require_form_session(
    state: &ApiState,
    headers: &HeaderMap,
    method: &Method,
    presented: Option<&str>,
) -> Result<AdminSession, Response> {
    let session = session_of(state, headers).await?;

    if is_write(method) {
        let allowed = match presented {
            Some(presented) => auth::matches_form_token(&session.form_token, presented),
            None => false,
        };
        if !allowed {
            return Err(problem(
                StatusCode::FORBIDDEN,
                "forbidden",
                Some("the form token does not belong to the session".to_string()),
            ));
        }
    }

    Ok(session)
}

/// Finds the session of a request, or the reason the request is refused.
pub async fn session_of(state: &ApiState, headers: &HeaderMap) -> Result<AdminSession, Response> {
    let token = match cookie_value(headers, SESSION_COOKIE) {
        Some(token) => token,
        None => {
            return Err(problem(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                Some("the session cookie is missing".to_string()),
            ))
        }
    };

    let session = match state.sessions.load_session(auth::hash_token(&token)).await {
        Ok(Some(session)) => session,
        Ok(None) => {
            return Err(problem(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                Some("the session is unknown".to_string()),
            ))
        }
        Err(failure) => {
            return Err(problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "temporarily_unavailable",
                Some(failure.reason),
            ))
        }
    };

    if !auth::is_usable(&session, state.clock.now()) {
        return Err(problem(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            Some("the session ended".to_string()),
        ));
    }

    Ok(AdminSession {
        id: session.id.clone(),
        operator_id: session.operator_id,
        csrf_token_hash: session.csrf_token_hash,
        form_token: auth::form_token(&token, &session.id),
        expires_at: session.expires_at,
    })
}

/// Reports whether the request changes the stored state.
fn is_write(method: &Method) -> bool {
    matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    )
}

/// Reads one cookie out of the request.
fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find_map(|header| {
            header
                .split(';')
                .filter_map(|pair| pair.trim().split_once('='))
                .find_map(|(key, value)| {
                    if key == name {
                        Some(value.to_string())
                    } else {
                        None
                    }
                })
        })
}

/// The cookie that carries the session.
pub fn session_cookie(token: &str) -> String {
    format!(
        "{SESSION_COOKIE}={token}; HttpOnly; SameSite=Strict; Secure; Path=/; Max-Age={}",
        auth::SESSION_LIFETIME_HOURS * 3600
    )
}

/// The cookie that ends the session.
pub fn cleared_cookie() -> String {
    format!("{SESSION_COOKIE}=; HttpOnly; SameSite=Strict; Secure; Path=/; Max-Age=0")
}
