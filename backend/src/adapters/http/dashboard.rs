//! The pages of the operator dashboard.
//!
//! The dashboard is the place where the operator resolves the checkpoints that wait for
//! a decision. It renders its pages on the server, so a page works without a script and
//! every action is a real form that the keyboard can reach.
//!
//! The pages live outside the versioned API: the contract describes the JSON of the
//! service, while the dashboard is the human side of the same use cases.

use askama::Template;
use axum::extract::rejection::{FormRejection, QueryRejection};
use axum::extract::{Form, Path, Query, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use chrono::{
    DateTime, Duration, LocalResult, NaiveDate, NaiveDateTime, SecondsFormat, TimeZone, Utc,
};
use chrono_tz::{OffsetComponents, Tz};
use serde::Deserialize;
use uuid::Uuid;

use crate::adapters::http::admin::{self, AdminSession};
use crate::adapters::http::{pairing_failure, problem, ApiState};
use crate::application::auth;
use crate::application::ingestion::MeasurementRequest;
use crate::application::pairing::Pairing;
use crate::application::review::{
    parse_version_token, CandidateView, CheckpointView, Review, ReviewError, Reviewer,
    SelectionRequest, SelectionView,
};
use crate::application::trends::{TrendError, TrendPoint, Trends, MAXIMUM_RANGE_DAYS};
use spo2_tracker_domain::checkpoint::CheckpointId;
use spo2_tracker_domain::measurement::{Measurement, ReadingField};
use spo2_tracker_domain::reconciliation::{AcceptedSource, CheckpointOutcome, OutcomeStatus};

/// The stylesheet of the dashboard.
const STYLES: &str = include_str!("../../../static/dashboard.css");

/// The days the pending list covers when the operator names no range.
const DEFAULT_RANGE_DAYS: i64 = 365;

/// The days the trends cover when the operator names no range.
const DEFAULT_TREND_DAYS: i64 = 14;

/// The code of the filter that asks for every checkpoint.
const ALL_CHECKPOINTS: &str = "all";

/// The chart library of the dashboard.
///
/// The bundle ships with the backend, so the graphs work on a network without an
/// internet connection.
const CHART_BUNDLE: &str = include_str!("../../../static/chart.umd.js");

/// The encoder of the QR codes of the dashboard.
///
/// The bundle ships with the backend, so the code of a pairing can be drawn on a
/// network without an internet connection.
const QRCODE_BUNDLE: &str = include_str!("../../../static/qrcode.js");

/// Builds the router of the dashboard.
pub fn router(state: ApiState) -> Router {
    Router::new()
        .route("/", get(root))
        .route("/sign-in", get(sign_in_page).post(sign_in))
        .route("/sign-out", post(sign_out))
        .route("/review", get(pending))
        .route("/review/{record_id}", get(checkpoint_page))
        .route("/review/{record_id}/decide", post(decide))
        .route(
            "/review/{record_id}/discard",
            get(discard_page).post(discard),
        )
        .route("/trends", get(trends_page))
        .route("/pairing", get(pairing_page))
        .route("/dashboard.css", get(stylesheet))
        .route("/chart.umd.js", get(chart_bundle))
        .route("/qrcode.js", get(qrcode_bundle))
        .fallback(unknown_page)
        .with_state(state)
}

/// The page the dashboard starts at.
async fn root(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    match admin::session_of(&state, &headers).await {
        Ok(_) => redirect(StatusCode::SEE_OTHER, "/dashboard/review"),
        Err(_) => redirect(StatusCode::SEE_OTHER, "/dashboard/sign-in"),
    }
}

/// The form the operator signs in with.
#[derive(Deserialize)]
pub struct SignInForm {
    pub username: String,
    pub password: String,
}

/// The form that ends the session.
#[derive(Deserialize)]
pub struct SignOutForm {
    pub csrf_token: String,
}

/// The decision the operator makes.
#[derive(Deserialize)]
pub struct DecisionForm {
    pub csrf_token: String,
    pub expected_review_version: String,
    pub action: String,
    #[serde(default)]
    pub candidate_id: Option<String>,
    #[serde(default)]
    pub spo2_percent: Option<String>,
    #[serde(default)]
    pub heart_rate_bpm: Option<String>,
    #[serde(default)]
    pub measured_at: Option<String>,
    #[serde(default)]
    pub entered_time_zone: Option<String>,
}

/// The discard the operator confirms.
#[derive(Deserialize)]
pub struct DiscardForm {
    pub csrf_token: String,
    pub expected_review_version: String,
}

/// The range of tracking dates the pending list shows.
#[derive(Deserialize)]
pub struct RangeQuery {
    pub from: Option<String>,
    pub through: Option<String>,
}

/// The message the pages carry after a decision.
#[derive(Deserialize)]
pub struct ResultQuery {
    pub result: Option<String>,
}

/// The range and the checkpoint the trends show.
#[derive(Deserialize)]
pub struct TrendQuery {
    pub from: Option<String>,
    pub through: Option<String>,
    pub checkpoint: Option<String>,
}

/// The page the operator signs in on.
#[derive(Template)]
#[template(path = "sign_in.html")]
struct SignInPage {
    title: &'static str,
    signed_in: bool,
    operator: String,
    form_token: String,
    username: String,
    feedback: String,
}

/// The list of the checkpoints that wait for a decision.
#[derive(Template)]
#[template(path = "pending.html")]
struct PendingPage {
    title: &'static str,
    signed_in: bool,
    operator: String,
    form_token: String,
    from: String,
    through: String,
    count: usize,
    conflicts: Vec<PendingRow>,
    feedback: String,
}

/// One checkpoint of the pending list.
struct PendingRow {
    record_id: String,
    tracking_date: String,
    checkpoint_label: &'static str,
    /// The versions of the checkpoint that wait for the decision.
    versions: Vec<PendingVersion>,
}

/// One version of a checkpoint of the pending list.
struct PendingVersion {
    source_label: String,
    spo2: String,
    heart_rate: String,
}

/// The page of one checkpoint.
#[derive(Template)]
#[template(path = "checkpoint.html")]
struct CheckpointPage {
    title: &'static str,
    signed_in: bool,
    operator: String,
    form_token: String,
    record_id: String,
    tracking_date: String,
    checkpoint_id: &'static str,
    checkpoint_label: &'static str,
    review_version: String,
    status_label: &'static str,
    needs_review: bool,
    source_label: String,
    has_accepted: bool,
    accepted_spo2: String,
    accepted_heart_rate: String,
    accepted_measured_at: String,
    versions: Vec<VersionColumn>,
    fields: Vec<CompareField>,
    decisions: Vec<DecisionRow>,
    discarded: Vec<ReadingRow>,
    zone: String,
    default_local: String,
    result: String,
    feedback: String,
}

/// One version of a checkpoint, as a column of the comparison.
struct VersionColumn {
    candidate_id: String,
    /// The number of the version, so the operator can name it.
    number: usize,
    source_label: String,
    /// The last decision kept this version.
    kept: bool,
    arrived_later: bool,
}

/// One field of a reading, as a row of the comparison.
struct CompareField {
    label: &'static str,
    /// The versions disagree on this field.
    disagrees: bool,
    /// The value of the field in every version, in the order of the versions.
    cells: Vec<CompareCell>,
}

/// The value of a field in one version.
struct CompareCell {
    text: String,
    note: String,
    /// The version stands out with this value.
    different: bool,
}

/// One reading of a checkpoint.
struct CandidateRow {
    source_label: String,
    spo2: String,
    heart_rate: String,
    measured_at: String,
}

/// One decision of the operator.
struct DecisionRow {
    decided_at: String,
    reviewer_label: String,
    action_label: &'static str,
    details: String,
    reviewed_version: String,
}

/// One measurement of the history.
struct ReadingRow {
    spo2: String,
    heart_rate: String,
    measured_at: String,
}

/// The page that confirms a discard.
#[derive(Template)]
#[template(path = "discard.html")]
struct DiscardPage {
    title: &'static str,
    signed_in: bool,
    operator: String,
    form_token: String,
    record_id: String,
    tracking_date: String,
    checkpoint_id: &'static str,
    checkpoint_label: &'static str,
    review_version: String,
    candidate_count: usize,
    candidates: Vec<CandidateRow>,
    feedback: String,
}

/// The page that answers a page which is not there.
#[derive(Template)]
#[template(path = "error.html")]
struct ErrorPage {
    title: &'static str,
    signed_in: bool,
    operator: String,
    form_token: String,
    message: String,
}

/// The page that pairs a phone with the backend.
#[derive(Template)]
#[template(path = "pairing.html")]
struct PairingPage {
    title: &'static str,
    signed_in: bool,
    operator: String,
    form_token: String,
    endpoint: String,
    fingerprint: String,
    expires_at: String,
    /// The payload of the contract, as the phone reads it.
    payload: String,
}

/// The page with the trends of the checkpoints.
#[derive(Template)]
#[template(path = "trends.html")]
struct TrendsPage {
    title: &'static str,
    signed_in: bool,
    operator: String,
    form_token: String,
    from: String,
    through: String,
    checkpoint_options: Vec<CheckpointOption>,
    rows: Vec<TrendRow>,
    chart_data: String,
    feedback: String,
}

/// One checkpoint of the filter of the trends.
struct CheckpointOption {
    code: String,
    label: String,
    selected: bool,
}

/// One row of the table of the trends.
struct TrendRow {
    tracking_date: String,
    checkpoint_label: String,
    spo2: String,
    heart_rate: String,
    measured_at: String,
    source: String,
    status: String,
}

/// One checkpoint of the graphs of the trends.
struct TrendSeries {
    label: String,
    /// The saturation of every day, empty where the day is a gap.
    spo2: Vec<Option<f64>>,
    /// The heart rate of every day, empty where the day is a gap.
    heart_rate: Vec<Option<f64>>,
    /// The days that wait for a decision.
    unresolved: Vec<usize>,
}

/// The page the operator signs in on.
async fn sign_in_page(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    if admin::session_of(&state, &headers).await.is_ok() {
        return redirect(StatusCode::SEE_OTHER, "/dashboard/review");
    }
    html(sign_in_model(String::new(), String::new()))
}

/// Signs the operator in.
async fn sign_in(
    State(state): State<ApiState>,
    form: Result<Form<SignInForm>, FormRejection>,
) -> Response {
    let form = match form {
        Ok(Form(form)) => form,
        Err(_) => {
            return html_status(
                StatusCode::BAD_REQUEST,
                &sign_in_model(
                    String::new(),
                    "The sign-in form is not readable.".to_string(),
                ),
            )
        }
    };

    if !state.admin_enabled {
        return html_status(
            StatusCode::SERVICE_UNAVAILABLE,
            &sign_in_model(
                form.username.clone(),
                "The dashboard has no operator credential.".to_string(),
            ),
        );
    }

    let operator = match state
        .sessions
        .load_operator(form.username.trim().to_string())
        .await
    {
        Ok(Some(operator)) => operator,
        Ok(None) => {
            return html_status(
                StatusCode::UNAUTHORIZED,
                &sign_in_model(
                    form.username.clone(),
                    "The operator is unknown.".to_string(),
                ),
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

    if !auth::verify_password(&operator.password_hash, &form.password) {
        return html_status(
            StatusCode::UNAUTHORIZED,
            &sign_in_model(form.username.clone(), "The password is wrong.".to_string()),
        );
    }

    let started = match admin::start_session(&state, operator.id.clone()).await {
        Ok(started) => started,
        Err(refusal) => return refusal,
    };

    let mut response = redirect(StatusCode::SEE_OTHER, "/dashboard/review");
    response
        .headers_mut()
        .insert(header::SET_COOKIE, started.cookie.parse().unwrap());
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

/// Ends the session of the operator.
async fn sign_out(
    State(state): State<ApiState>,
    headers: HeaderMap,
    method: Method,
    form: Result<Form<SignOutForm>, FormRejection>,
) -> Response {
    let form = match form {
        Ok(Form(form)) => form,
        Err(_) => return error_page(StatusCode::BAD_REQUEST, "The form is not readable."),
    };

    let session = match admin::require_form_session(
        &state,
        &headers,
        &method,
        Some(&form.csrf_token),
    )
    .await
    {
        Ok(session) => session,
        Err(refusal) if refusal.status() == StatusCode::UNAUTHORIZED => {
            return redirect(StatusCode::SEE_OTHER, "/dashboard/sign-in")
        }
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

    let mut response = redirect(StatusCode::SEE_OTHER, "/dashboard/sign-in");
    response
        .headers_mut()
        .insert(header::SET_COOKIE, admin::cleared_cookie().parse().unwrap());
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

/// The checkpoints that wait for a decision.
async fn pending(
    State(state): State<ApiState>,
    headers: HeaderMap,
    query: Result<Query<RangeQuery>, QueryRejection>,
) -> Response {
    let session = match admin::session_of(&state, &headers).await {
        Ok(session) => session,
        Err(refusal) if refusal.status() == StatusCode::UNAUTHORIZED => {
            return redirect(StatusCode::SEE_OTHER, "/dashboard/sign-in")
        }
        Err(refusal) => return refusal,
    };

    let today = state.clock.now().date_naive();
    let mut from = today - Duration::days(DEFAULT_RANGE_DAYS);
    let mut through = today;
    let mut feedback = String::new();

    if let Ok(Query(range)) = query {
        if let Some(value) = range.from {
            match NaiveDate::parse_from_str(&value, "%Y-%m-%d") {
                Ok(date) => from = date,
                Err(_) => feedback = format!("The start date {value} is not a date."),
            }
        }
        if let Some(value) = range.through {
            match NaiveDate::parse_from_str(&value, "%Y-%m-%d") {
                Ok(date) => through = date,
                Err(_) => feedback = format!("The end date {value} is not a date."),
            }
        }
    }

    let review = Review::new(state.review.clone());
    let conflicts = match review.list_conflicts(from, through).await {
        Ok(conflicts) => conflicts,
        Err(ReviewError::InvalidRequest(detail)) => {
            feedback = format!("The range is not usable: {detail}");
            Vec::new()
        }
        Err(failure) => return review_failure(failure),
    };

    let rows = conflicts
        .into_iter()
        .map(|conflict| PendingRow {
            record_id: conflict.checkpoint_record_id.to_string(),
            tracking_date: conflict.tracking_date.to_string(),
            checkpoint_label: checkpoint_label(conflict.checkpoint_id),
            versions: conflict
                .versions
                .iter()
                .map(|version| PendingVersion {
                    source_label: version.device_label.clone(),
                    spo2: format!("{} %", version.measurement.spo2().percent()),
                    heart_rate: format!(
                        "{} bpm",
                        version.measurement.heart_rate().beats_per_minute()
                    ),
                })
                .collect(),
        })
        .collect::<Vec<_>>();

    let operator = operator_label(&state, &session).await;
    let model = PendingPage {
        title: "Pending reviews",
        signed_in: true,
        operator,
        form_token: session.form_token.clone(),
        from: from.to_string(),
        through: through.to_string(),
        count: rows.len(),
        conflicts: rows,
        feedback,
    };
    html(model)
}

/// The page of one checkpoint.
async fn checkpoint_page(
    State(state): State<ApiState>,
    Path(record_id): Path<String>,
    headers: HeaderMap,
    query: Result<Query<ResultQuery>, QueryRejection>,
) -> Response {
    let session = match admin::session_of(&state, &headers).await {
        Ok(session) => session,
        Err(refusal) if refusal.status() == StatusCode::UNAUTHORIZED => {
            return redirect(StatusCode::SEE_OTHER, "/dashboard/sign-in")
        }
        Err(refusal) => return refusal,
    };

    let id = match Uuid::parse_str(&record_id) {
        Ok(id) => id,
        Err(_) => return error_page(StatusCode::NOT_FOUND, "The checkpoint is unknown."),
    };

    let result = match query {
        Ok(Query(query)) => result_message(query.result.as_deref()),
        Err(_) => String::new(),
    };

    render_checkpoint(&state, &session, id, result, String::new(), StatusCode::OK).await
}

/// Records the decision of the operator.
async fn decide(
    State(state): State<ApiState>,
    Path(record_id): Path<String>,
    headers: HeaderMap,
    method: Method,
    form: Result<Form<DecisionForm>, FormRejection>,
) -> Response {
    let form = match form {
        Ok(Form(form)) => form,
        Err(_) => {
            return error_page(
                StatusCode::BAD_REQUEST,
                "The form of the decision is not readable.",
            )
        }
    };

    let session = match admin::require_form_session(
        &state,
        &headers,
        &method,
        Some(&form.csrf_token),
    )
    .await
    {
        Ok(session) => session,
        Err(refusal) if refusal.status() == StatusCode::UNAUTHORIZED => {
            return redirect(StatusCode::SEE_OTHER, "/dashboard/sign-in")
        }
        Err(refusal) => return refusal,
    };

    let id = match Uuid::parse_str(&record_id) {
        Ok(id) => id,
        Err(_) => return error_page(StatusCode::NOT_FOUND, "The checkpoint is unknown."),
    };

    let version = match parse_version_token(&form.expected_review_version) {
        Some(version) => version,
        None => {
            return render_checkpoint(
                &state,
                &session,
                id,
                String::new(),
                "The review version of the page is not known. Load the page again.".to_string(),
                StatusCode::BAD_REQUEST,
            )
            .await
        }
    };

    let selection = match selection_of(&form) {
        Ok(selection) => selection,
        Err(detail) => {
            return render_checkpoint(
                &state,
                &session,
                id,
                String::new(),
                detail,
                StatusCode::BAD_REQUEST,
            )
            .await
        }
    };

    let reviewer = match reviewer_of(&state, &session).await {
        Ok(reviewer) => reviewer,
        Err(refusal) => return refusal,
    };

    let review = Review::new(state.review.clone());
    match review
        .decide(id, version, selection, reviewer, state.clock.now())
        .await
    {
        Ok(_) => redirect(
            StatusCode::SEE_OTHER,
            &format!(
                "/dashboard/review/{record_id}?result={}",
                result_key(&form.action)
            ),
        ),
        Err(failure) => {
            let (status, feedback) = review_feedback(failure);
            render_checkpoint(&state, &session, id, String::new(), feedback, status).await
        }
    }
}

/// The page that asks the operator to confirm a discard.
async fn discard_page(
    State(state): State<ApiState>,
    Path(record_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let session = match admin::session_of(&state, &headers).await {
        Ok(session) => session,
        Err(refusal) if refusal.status() == StatusCode::UNAUTHORIZED => {
            return redirect(StatusCode::SEE_OTHER, "/dashboard/sign-in")
        }
        Err(refusal) => return refusal,
    };

    let id = match Uuid::parse_str(&record_id) {
        Ok(id) => id,
        Err(_) => return error_page(StatusCode::NOT_FOUND, "The checkpoint is unknown."),
    };

    render_discard(&state, &session, id, String::new(), StatusCode::OK).await
}

/// Discards the readings of a checkpoint.
async fn discard(
    State(state): State<ApiState>,
    Path(record_id): Path<String>,
    headers: HeaderMap,
    method: Method,
    form: Result<Form<DiscardForm>, FormRejection>,
) -> Response {
    let form = match form {
        Ok(Form(form)) => form,
        Err(_) => {
            return error_page(
                StatusCode::BAD_REQUEST,
                "The form of the discard is not readable.",
            )
        }
    };

    let session = match admin::require_form_session(
        &state,
        &headers,
        &method,
        Some(&form.csrf_token),
    )
    .await
    {
        Ok(session) => session,
        Err(refusal) if refusal.status() == StatusCode::UNAUTHORIZED => {
            return redirect(StatusCode::SEE_OTHER, "/dashboard/sign-in")
        }
        Err(refusal) => return refusal,
    };

    let id = match Uuid::parse_str(&record_id) {
        Ok(id) => id,
        Err(_) => return error_page(StatusCode::NOT_FOUND, "The checkpoint is unknown."),
    };

    let version = match parse_version_token(&form.expected_review_version) {
        Some(version) => version,
        None => {
            return render_discard(
                &state,
                &session,
                id,
                "The review version of the page is not known. Load the page again.".to_string(),
                StatusCode::BAD_REQUEST,
            )
            .await
        }
    };

    let reviewer = match reviewer_of(&state, &session).await {
        Ok(reviewer) => reviewer,
        Err(refusal) => return refusal,
    };

    let review = Review::new(state.review.clone());
    match review
        .decide(
            id,
            version,
            SelectionRequest::DiscardAll,
            reviewer,
            state.clock.now(),
        )
        .await
    {
        Ok(_) => redirect(
            StatusCode::SEE_OTHER,
            &format!("/dashboard/review/{record_id}?result=discarded"),
        ),
        Err(failure) => {
            let (status, feedback) = review_feedback(failure);
            render_discard(&state, &session, id, feedback, status).await
        }
    }
}

/// The stylesheet of the dashboard.
async fn stylesheet() -> Response {
    let mut response = (StatusCode::OK, STYLES).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        "text/css; charset=utf-8".parse().unwrap(),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

/// The trend of the checkpoints over a range of days.
///
/// The graphs and the table show the same outcome of every checkpoint, so a value in the
/// graph and a row in the table always agree.
async fn trends_page(
    State(state): State<ApiState>,
    headers: HeaderMap,
    query: Result<Query<TrendQuery>, QueryRejection>,
) -> Response {
    let session = match admin::session_of(&state, &headers).await {
        Ok(session) => session,
        Err(refusal) if refusal.status() == StatusCode::UNAUTHORIZED => {
            return redirect(StatusCode::SEE_OTHER, "/dashboard/sign-in")
        }
        Err(refusal) => return refusal,
    };

    let today = state.clock.now().date_naive();
    let mut from = today - Duration::days(DEFAULT_TREND_DAYS);
    let mut through = today;
    let mut checkpoint = None;
    let mut feedback = String::new();

    if let Ok(Query(range)) = query {
        if let Some(value) = range.from {
            match NaiveDate::parse_from_str(&value, "%Y-%m-%d") {
                Ok(date) => from = date,
                Err(_) => feedback = format!("The start date {value} is not a date."),
            }
        }
        if let Some(value) = range.through {
            match NaiveDate::parse_from_str(&value, "%Y-%m-%d") {
                Ok(date) => through = date,
                Err(_) => feedback = format!("The end date {value} is not a date."),
            }
        }
        if let Some(value) = range.checkpoint {
            if value != ALL_CHECKPOINTS {
                match CheckpointId::from_code(&value) {
                    Some(id) => checkpoint = Some(id),
                    None => feedback = format!("The checkpoint {value} is not known."),
                }
            }
        }
    }

    if through < from {
        feedback = "The range ended before it started, so the last days are shown.".to_string();
        from = today - Duration::days(DEFAULT_TREND_DAYS);
        through = today;
    }
    if (through - from).num_days() >= MAXIMUM_RANGE_DAYS {
        feedback =
            format!("The range is limited to {MAXIMUM_RANGE_DAYS} days, so it was shortened.");
        through = from + Duration::days(MAXIMUM_RANGE_DAYS - 1);
    }

    let trends = Trends::new(state.review.clone());
    let points = match trends.query(from, through, checkpoint).await {
        Ok(points) => points,
        Err(TrendError::InvalidRequest(detail)) => {
            feedback = format!("The range is not usable: {detail}");
            Vec::new()
        }
        Err(TrendError::Storage(failure)) => {
            return problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "temporarily_unavailable",
                Some(failure.reason),
            )
        }
    };

    let operator = operator_label(&state, &session).await;
    let model = trends_model(
        &points, from, through, checkpoint, &session, operator, feedback,
    );
    html(model)
}

/// The page that hands a pairing code to a phone.
///
/// The code is short-lived and can be used once, so the page issues a fresh one
/// every time it is opened.
async fn pairing_page(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    let session = match admin::session_of(&state, &headers).await {
        Ok(session) => session,
        Err(refusal) if refusal.status() == StatusCode::UNAUTHORIZED => {
            return redirect(StatusCode::SEE_OTHER, "/dashboard/sign-in")
        }
        Err(refusal) => return refusal,
    };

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

    // The payload of the page is the payload of the contract, so the phone reads
    // the very same code as the one the versioned API hands out.
    let payload = admin::PairingQrBody {
        version: qr.version(),
        endpoint: qr.endpoint().to_string(),
        server_key_sha256: qr.server_key_sha256().to_string(),
        pairing_code: qr.pairing_code().to_string(),
        expires_at: qr.expires_at().to_rfc3339_opts(SecondsFormat::Millis, true),
    };
    let payload = serde_json::to_string(&payload).unwrap_or_default();

    let operator = operator_label(&state, &session).await;
    let model = PairingPage {
        title: "Pair a phone",
        signed_in: true,
        operator,
        form_token: session.form_token.clone(),
        endpoint: qr.endpoint().to_string(),
        fingerprint: qr.server_key_sha256().to_string(),
        expires_at: format_moment(qr.expires_at()),
        payload: safe_json(&payload),
    };
    html(model)
}

/// The QR encoder of the dashboard.
async fn qrcode_bundle() -> Response {
    let mut response = (StatusCode::OK, QRCODE_BUNDLE).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        "text/javascript; charset=utf-8".parse().unwrap(),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

/// The chart library of the dashboard.
async fn chart_bundle() -> Response {
    let mut response = (StatusCode::OK, CHART_BUNDLE).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        "text/javascript; charset=utf-8".parse().unwrap(),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

/// The model of the page with the trends.
fn trends_model(
    points: &[TrendPoint],
    from: NaiveDate,
    through: NaiveDate,
    checkpoint: Option<CheckpointId>,
    session: &AdminSession,
    operator: String,
    feedback: String,
) -> TrendsPage {
    let slots: Vec<CheckpointId> = match checkpoint {
        Some(checkpoint) => vec![checkpoint],
        None => CheckpointId::ALL.to_vec(),
    };

    let days = (through - from).num_days() as usize + 1;
    let mut series: Vec<TrendSeries> = slots
        .iter()
        .map(|slot| TrendSeries {
            label: checkpoint_label(*slot).to_string(),
            spo2: vec![None; days],
            heart_rate: vec![None; days],
            unresolved: Vec::new(),
        })
        .collect();

    let mut rows = Vec::with_capacity(points.len());
    for point in points {
        let slot = slots
            .iter()
            .position(|slot| *slot == point.checkpoint_id)
            .unwrap_or(0);
        let day = (point.tracking_date - from).num_days() as usize;
        if day >= days {
            continue;
        }

        if let Some(measurement) = point.measurement() {
            series[slot].spo2[day] = Some(measurement.spo2().percent());
            series[slot].heart_rate[day] = Some(measurement.heart_rate().beats_per_minute() as f64);
        }
        if matches!(point.outcome, CheckpointOutcome::NeedsReview) {
            series[slot].unresolved.push(day);
        }

        let (spo2, heart_rate, measured_at, source, status) = describe(&point.outcome);
        rows.push(TrendRow {
            tracking_date: point.tracking_date.to_string(),
            checkpoint_label: checkpoint_label(point.checkpoint_id).to_string(),
            spo2,
            heart_rate,
            measured_at,
            source,
            status,
        });
    }

    let labels: Vec<String> = (0..days)
        .map(|day| {
            (from + Duration::days(day as i64))
                .format("%m-%d")
                .to_string()
        })
        .collect();
    let dates: Vec<String> = (0..days)
        .map(|day| (from + Duration::days(day as i64)).to_string())
        .collect();

    let checkpoint_options = std::iter::once(CheckpointOption {
        code: ALL_CHECKPOINTS.to_string(),
        label: "Every checkpoint".to_string(),
        selected: checkpoint.is_none(),
    })
    .chain(slots.iter().map(|slot| CheckpointOption {
        code: slot.code().to_string(),
        label: checkpoint_label(*slot).to_string(),
        selected: checkpoint == Some(*slot),
    }))
    .collect();

    TrendsPage {
        title: "Trends",
        signed_in: true,
        operator,
        form_token: session.form_token.clone(),
        from: from.to_string(),
        through: through.to_string(),
        checkpoint_options,
        rows,
        chart_data: chart_data(&series, &labels, &dates),
        feedback,
    }
}

/// The values of one outcome, in words.
fn describe(outcome: &CheckpointOutcome) -> (String, String, String, String, String) {
    match outcome {
        CheckpointOutcome::Accepted(accepted) => {
            let measurement = accepted.measurement();
            (
                format!("{} %", measurement.spo2().percent()),
                format!("{} bpm", measurement.heart_rate().beats_per_minute()),
                format_measurement(*measurement),
                match accepted.source() {
                    AcceptedSource::Device => "A reading of a phone".to_string(),
                    AcceptedSource::Manual => "Entered by the operator".to_string(),
                },
                "Accepted".to_string(),
            )
        }
        CheckpointOutcome::NeedsReview => (
            "—".to_string(),
            "—".to_string(),
            "—".to_string(),
            "A phone".to_string(),
            "Waiting for a decision".to_string(),
        ),
        CheckpointOutcome::Discarded => (
            "—".to_string(),
            "—".to_string(),
            "—".to_string(),
            "A phone".to_string(),
            "Discarded".to_string(),
        ),
        CheckpointOutcome::Missing => (
            "—".to_string(),
            "—".to_string(),
            "—".to_string(),
            "—".to_string(),
            "No reading".to_string(),
        ),
    }
}

/// The JSON of a payload, safe to put into a script block of a page.
///
/// A "<" would end the script block, so it travels as an escape.
fn safe_json(json: &str) -> String {
    json.replace('<', "\\u003c")
}

/// The data of the graphs, as the page carries it.
fn chart_data(series: &[TrendSeries], labels: &[String], dates: &[String]) -> String {
    let mut parts = Vec::with_capacity(series.len());
    for one in series {
        parts.push(serde_json::json!({
            "label": one.label,
            "spo2": one.spo2,
            "heartRate": one.heart_rate,
            "unresolved": one.unresolved,
        }));
    }
    let chart = serde_json::json!({
        "labels": labels,
        "dates": dates,
        "series": parts,
    });
    safe_json(&chart.to_string())
}

/// The page of a path that has no page.
async fn unknown_page() -> Response {
    error_page(
        StatusCode::NOT_FOUND,
        "This page of the dashboard is not known.",
    )
}

/// Renders the page of a checkpoint.
async fn render_checkpoint(
    state: &ApiState,
    session: &AdminSession,
    id: Uuid,
    result: String,
    feedback: String,
    status: StatusCode,
) -> Response {
    let review = Review::new(state.review.clone());
    let view = match review.load_checkpoint(id).await {
        Ok(view) => view,
        Err(ReviewError::NotFound) => {
            return error_page(StatusCode::NOT_FOUND, "The checkpoint is unknown.")
        }
        Err(failure) => return review_failure(failure),
    };

    let operator = operator_label(state, session).await;
    let zone = subject_zone(state).await;
    let default_local = local_now(state, &zone);
    let model = checkpoint_model(
        &view,
        session,
        operator,
        zone,
        default_local,
        result,
        feedback,
    );
    html_status(status, &model)
}

/// Renders the page that confirms a discard.
async fn render_discard(
    state: &ApiState,
    session: &AdminSession,
    id: Uuid,
    feedback: String,
    status: StatusCode,
) -> Response {
    let review = Review::new(state.review.clone());
    let view = match review.load_checkpoint(id).await {
        Ok(view) => view,
        Err(ReviewError::NotFound) => {
            return error_page(StatusCode::NOT_FOUND, "The checkpoint is unknown.")
        }
        Err(failure) => return review_failure(failure),
    };

    let operator = operator_label(state, session).await;
    let model = DiscardPage {
        title: "Discard the readings",
        signed_in: true,
        operator,
        form_token: session.form_token.clone(),
        record_id: view.checkpoint_record_id.to_string(),
        tracking_date: view.tracking_date.to_string(),
        checkpoint_id: view.checkpoint_id.code(),
        checkpoint_label: checkpoint_label(view.checkpoint_id),
        review_version: view.review_version.clone(),
        candidate_count: view.candidates.len(),
        candidates: view.candidates.iter().map(candidate_row).collect(),
        feedback,
    };
    html_status(status, &model)
}

/// The model of the page of a checkpoint.
fn checkpoint_model(
    view: &CheckpointView,
    session: &AdminSession,
    operator: String,
    zone: String,
    default_local: String,
    result: String,
    feedback: String,
) -> CheckpointPage {
    let kept = kept_candidate(view);
    let versions = versions(view, kept);
    let fields = comparison(view);

    let decisions = view
        .decisions
        .iter()
        .map(|decision| DecisionRow {
            decided_at: format_moment(decision.decided_at),
            reviewer_label: decision.reviewer_label.clone(),
            action_label: action_label(decision),
            details: decision_details(decision, view),
            reviewed_version: decision.reviewed_version.clone(),
        })
        .collect();

    CheckpointPage {
        title: "Review a checkpoint",
        signed_in: true,
        operator,
        form_token: session.form_token.clone(),
        record_id: view.checkpoint_record_id.to_string(),
        tracking_date: view.tracking_date.to_string(),
        checkpoint_id: view.checkpoint_id.code(),
        checkpoint_label: checkpoint_label(view.checkpoint_id),
        review_version: view.review_version.clone(),
        status_label: status_label(view.outcome.status),
        needs_review: view.outcome.status == OutcomeStatus::NeedsReview,
        source_label: source_label(view.outcome.source),
        has_accepted: view.outcome.measurement.is_some(),
        accepted_spo2: view
            .outcome
            .measurement
            .as_ref()
            .map(|reading| format!("{} %", reading.spo2().percent()))
            .unwrap_or_default(),
        accepted_heart_rate: view
            .outcome
            .measurement
            .as_ref()
            .map(|reading| format!("{} bpm", reading.heart_rate().beats_per_minute()))
            .unwrap_or_default(),
        accepted_measured_at: view
            .outcome
            .measurement
            .as_ref()
            .map(|reading| format_measurement(*reading))
            .unwrap_or_default(),
        versions,
        fields,
        decisions,
        discarded: view.discarded.iter().map(reading_row).collect(),
        zone,
        default_local,
        result,
        feedback,
    }
}

/// The versions of a checkpoint, as the columns of the comparison.
///
/// The columns keep the order of the candidates, so the cells of every field line up
/// with the version they belong to.
fn versions(view: &CheckpointView, kept: Option<Uuid>) -> Vec<VersionColumn> {
    view.candidates
        .iter()
        .enumerate()
        .map(|(index, candidate)| VersionColumn {
            candidate_id: candidate.candidate_id.to_string(),
            number: index + 1,
            source_label: candidate.device_label.clone(),
            kept: kept == Some(candidate.candidate_id),
            arrived_later: candidate.arrived_later,
        })
        .collect()
}

/// The fields of a reading, as the rows of the comparison.
///
/// The rows are the fields of one piece of data and the columns are its versions, so
/// the versions of that piece of data stand side by side. The fields the versions
/// disagree on are marked, and a version whose value stands out is marked as well.
fn comparison(view: &CheckpointView) -> Vec<CompareField> {
    vec![
        compare_field(
            "Saturation",
            Some(ReadingField::Saturation),
            view,
            |candidate| {
                (
                    format!("{} %", candidate.measurement.spo2().percent()),
                    String::new(),
                )
            },
        ),
        compare_field(
            "Heart rate",
            Some(ReadingField::HeartRate),
            view,
            |candidate| {
                (
                    format!(
                        "{} bpm",
                        candidate.measurement.heart_rate().beats_per_minute()
                    ),
                    String::new(),
                )
            },
        ),
        compare_field(
            "Measured at",
            Some(ReadingField::Instant),
            view,
            |candidate| {
                (
                    format_moment(candidate.measurement.measured_at()),
                    format_measurement(candidate.measurement),
                )
            },
        ),
        compare_field("Received at", None, view, |candidate| {
            (format_moment(candidate.recorded_at), String::new())
        }),
        compare_field("Revision", None, view, |candidate| {
            (candidate.revision.to_string(), String::new())
        }),
    ]
}

/// One field of the comparison, with the value of every version.
fn compare_field(
    label: &'static str,
    field: Option<ReadingField>,
    view: &CheckpointView,
    value: fn(&CandidateView) -> (String, String),
) -> CompareField {
    let disagrees = field
        .map(|field| view.disagreements.contains(&field))
        .unwrap_or(false);

    let cells = view
        .candidates
        .iter()
        .map(|candidate| {
            let (text, note) = value(candidate);
            CompareCell {
                text,
                note,
                different: field
                    .map(|field| candidate.minority.contains(&field))
                    .unwrap_or(false),
            }
        })
        .collect();

    CompareField {
        label,
        disagrees,
        cells,
    }
}

/// The model of one reading of a checkpoint.
fn candidate_row(candidate: &CandidateView) -> CandidateRow {
    CandidateRow {
        source_label: candidate.device_label.clone(),
        spo2: format!("{} %", candidate.measurement.spo2().percent()),
        heart_rate: format!(
            "{} bpm",
            candidate.measurement.heart_rate().beats_per_minute()
        ),
        measured_at: format_measurement(candidate.measurement),
    }
}

/// The model of one measurement of the history.
fn reading_row(measurement: &Measurement) -> ReadingRow {
    ReadingRow {
        spo2: format!("{} %", measurement.spo2().percent()),
        heart_rate: format!("{} bpm", measurement.heart_rate().beats_per_minute()),
        measured_at: format_measurement(*measurement),
    }
}

/// The candidate the last decision kept.
fn kept_candidate(view: &CheckpointView) -> Option<Uuid> {
    view.decisions
        .iter()
        .rev()
        .find_map(|decision| match decision.selection {
            SelectionView::KeepCandidate { candidate_id } => Some(candidate_id),
            _ => None,
        })
}

/// The name of the action a decision made.
fn action_label(decision: &crate::application::review::DecisionView) -> &'static str {
    match decision.selection {
        SelectionView::KeepCandidate { .. } => "Kept one reading",
        SelectionView::DiscardAll => "Discarded every reading",
        SelectionView::EnterReplacement { .. } => "Entered a replacement",
    }
}

/// What a decision did, in words.
fn decision_details(
    decision: &crate::application::review::DecisionView,
    view: &CheckpointView,
) -> String {
    match &decision.selection {
        SelectionView::KeepCandidate { candidate_id } => match view
            .candidates
            .iter()
            .find(|candidate| candidate.candidate_id == *candidate_id)
        {
            Some(candidate) => format!(
                "Kept the reading of {} ({} and {} at {}).",
                candidate.device_label,
                candidate.measurement.spo2().percent(),
                candidate.measurement.heart_rate().beats_per_minute(),
                format_measurement(candidate.measurement)
            ),
            None => "Kept one reading.".to_string(),
        },
        SelectionView::DiscardAll => format!(
            "Discarded {} reading(s); the checkpoint became a gap.",
            view.candidates.len()
        ),
        SelectionView::EnterReplacement { measurement } => format!(
            "Entered {} and {} at {} by hand.",
            measurement.spo2().percent(),
            measurement.heart_rate().beats_per_minute(),
            format_measurement(*measurement)
        ),
    }
}

/// The name of the state of a checkpoint.
fn status_label(status: OutcomeStatus) -> &'static str {
    match status {
        OutcomeStatus::Missing => "Missing",
        OutcomeStatus::Accepted => "Accepted",
        OutcomeStatus::NeedsReview => "Waiting for a decision",
        OutcomeStatus::Discarded => "Discarded, the checkpoint is a gap",
    }
}

/// The name of the source of an accepted reading.
fn source_label(source: Option<AcceptedSource>) -> String {
    match source {
        Some(AcceptedSource::Device) => "A reading of a phone".to_string(),
        Some(AcceptedSource::Manual) => "Entered by the operator".to_string(),
        None => String::new(),
    }
}

/// The name of a checkpoint of a tracking day.
fn checkpoint_label(checkpoint_id: CheckpointId) -> &'static str {
    match checkpoint_id {
        CheckpointId::MorningQuiet => "Morning quiet",
        CheckpointId::Lunchtime => "Lunchtime",
        CheckpointId::Movement => "Movement",
        CheckpointId::SleepTime => "Sleep time",
    }
}

/// The moment of a decision, in words.
fn format_moment(moment: DateTime<Utc>) -> String {
    moment.format("%Y-%m-%d %H:%M:%S UTC").to_string()
}

/// The moment of a measurement, in the time zone it was entered with.
fn format_measurement(measurement: Measurement) -> String {
    let zone = measurement.entered_zone();
    format!(
        "{} ({})",
        measurement
            .measured_at()
            .with_timezone(&zone)
            .format("%Y-%m-%d %H:%M:%S"),
        zone.name()
    )
}

/// The choice the operator makes, read from the form.
fn selection_of(form: &DecisionForm) -> Result<SelectionRequest, String> {
    match form.action.as_str() {
        "keep_candidate" => {
            let candidate_id = form
                .candidate_id
                .as_deref()
                .ok_or("The reading to keep is missing.".to_string())?;
            let candidate_id = Uuid::parse_str(candidate_id)
                .map_err(|_| "The reading to keep is unknown.".to_string())?;
            Ok(SelectionRequest::KeepCandidate { candidate_id })
        }
        "enter_replacement" => Ok(SelectionRequest::EnterReplacement {
            measurement: measurement_of(form)?,
        }),
        action => Err(format!("The action {action} is not known.")),
    }
}

/// The measurement the operator entered, read from the form.
///
/// The moment is entered in the time zone of the reading, and the offset of that zone at
/// that moment belongs to the measurement, so the domain can check the two.
fn measurement_of(form: &DecisionForm) -> Result<MeasurementRequest, String> {
    let spo2 = form
        .spo2_percent
        .as_deref()
        .ok_or("The saturation is missing.".to_string())?
        .parse::<f64>()
        .map_err(|_| "The saturation is not a number.".to_string())?;
    let heart_rate = form
        .heart_rate_bpm
        .as_deref()
        .ok_or("The heart rate is missing.".to_string())?
        .parse::<i64>()
        .map_err(|_| "The heart rate is not a number.".to_string())?;
    let local = form
        .measured_at
        .as_deref()
        .ok_or("The moment of the measurement is missing.".to_string())?;
    let local = NaiveDateTime::parse_from_str(local, "%Y-%m-%dT%H:%M")
        .map_err(|_| "The moment of the measurement is not a date and a time.".to_string())?;
    let zone_name = form
        .entered_time_zone
        .as_deref()
        .ok_or("The time zone is missing.".to_string())?;
    let zone: Tz = zone_name
        .parse()
        .map_err(|_| format!("The time zone {zone_name} is not known."))?;

    let measured_at = match zone.from_local_datetime(&local) {
        LocalResult::Single(moment) => moment.with_timezone(&Utc),
        LocalResult::Ambiguous(moment, _) => moment.with_timezone(&Utc),
        LocalResult::None => {
            return Err(format!(
                "The moment {local} does not exist in the time zone {zone_name}."
            ))
        }
    };
    let local = measured_at.with_timezone(&zone);
    let zone_offset = local.offset();
    let offset_seconds =
        zone_offset.base_utc_offset().num_seconds() + zone_offset.dst_offset().num_seconds();
    let offset = (offset_seconds / 60) as i32;

    Ok(MeasurementRequest {
        spo2_percent: spo2,
        heart_rate_bpm: heart_rate,
        measured_at,
        entered_time_zone: zone_name.to_string(),
        entered_offset_minutes: offset,
    })
}

/// The message the pages carry after a decision.
fn result_message(result: Option<&str>) -> String {
    match result {
        Some("kept") => "The reading was kept.".to_string(),
        Some("replaced") => "The replacement was entered.".to_string(),
        Some("discarded") => {
            "The readings were discarded. They stay visible in the history.".to_string()
        }
        _ => String::new(),
    }
}

/// The message the pages carry after a decision, in the address.
fn result_key(action: &str) -> &'static str {
    match action {
        "keep_candidate" => "kept",
        "enter_replacement" => "replaced",
        _ => "kept",
    }
}

/// The operator that makes the decision.
async fn reviewer_of(state: &ApiState, session: &AdminSession) -> Result<Reviewer, Response> {
    match state
        .sessions
        .load_operator_by_id(session.operator_id.clone())
        .await
    {
        Ok(Some(operator)) => Ok(Reviewer {
            id: operator.id,
            label: operator.username,
        }),
        Ok(None) => Err(error_page(
            StatusCode::UNAUTHORIZED,
            "The operator of the session is unknown.",
        )),
        Err(failure) => Err(problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            Some(failure.reason),
        )),
    }
}

/// The name of the operator, for the pages.
async fn operator_label(state: &ApiState, session: &AdminSession) -> String {
    match state
        .sessions
        .load_operator_by_id(session.operator_id.clone())
        .await
    {
        Ok(Some(operator)) => operator.username,
        _ => session.operator_id.clone(),
    }
}

/// The time zone the subject is tracked in.
async fn subject_zone(state: &ApiState) -> String {
    match state.devices.load_subject().await {
        Ok(Some(subject)) => subject.tracking_time_zone,
        _ => "UTC".to_string(),
    }
}

/// The local time of the moment, in the time zone of the subject.
fn local_now(state: &ApiState, zone: &str) -> String {
    let now = state.clock.now();
    match zone.parse::<Tz>() {
        Ok(zone) => now
            .with_timezone(&zone)
            .format("%Y-%m-%dT%H:%M")
            .to_string(),
        Err(_) => now.format("%Y-%m-%dT%H:%M").to_string(),
    }
}

/// The model of the sign-in page.
fn sign_in_model(username: String, feedback: String) -> SignInPage {
    SignInPage {
        title: "Sign in",
        signed_in: false,
        operator: String::new(),
        form_token: String::new(),
        username,
        feedback,
    }
}

/// The page that answers a failure of the review.
fn error_page(status: StatusCode, message: &str) -> Response {
    let model = ErrorPage {
        title: "Something went wrong",
        signed_in: false,
        operator: String::new(),
        form_token: String::new(),
        message: message.to_string(),
    };
    html_status(status, &model)
}

/// The feedback of a failure of the review, for the operator.
fn review_feedback(failure: ReviewError) -> (StatusCode, String) {
    match failure {
        ReviewError::Stale => (
            StatusCode::CONFLICT,
            "This checkpoint changed while the page was open. Its readings are shown again below, decide again.".to_string(),
        ),
        ReviewError::NotInReview => (
            StatusCode::CONFLICT,
            "This checkpoint does not wait for a decision any more.".to_string(),
        ),
        ReviewError::InvalidRequest(detail) => (StatusCode::BAD_REQUEST, detail),
        ReviewError::NotFound => (StatusCode::NOT_FOUND, "The checkpoint is unknown.".to_string()),
        ReviewError::Storage(failure) => (
            StatusCode::SERVICE_UNAVAILABLE,
            failure.reason,
        ),
    }
}

/// The answer for a failure of the review.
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

/// Renders a page of the dashboard.
fn html<T: Template>(model: T) -> Response {
    html_status(StatusCode::OK, &model)
}

/// Renders a page of the dashboard with the status it answers with.
fn html_status<T: Template>(status: StatusCode, model: &T) -> Response {
    match model.render() {
        Ok(body) => {
            let mut response = (status, body).into_response();
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                "text/html; charset=utf-8".parse().unwrap(),
            );
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
            response
        }
        Err(error) => {
            tracing::error!(%error, "the page of the dashboard could not be rendered");
            problem(
                StatusCode::INTERNAL_SERVER_ERROR,
                "temporarily_unavailable",
                Some("the page could not be rendered".to_string()),
            )
        }
    }
}

/// Answers with a redirect.
fn redirect(status: StatusCode, location: &str) -> Response {
    let mut response = status.into_response();
    response
        .headers_mut()
        .insert(header::LOCATION, location.parse().unwrap());
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}
