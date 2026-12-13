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
use crate::adapters::http::text::{self, Text, Words};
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

/// The rows of the table of the values that one page holds.
const VALUES_PER_PAGE: usize = 25;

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
        .route("/language", get(language_switch))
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

/// The language the operator chooses on a page.
#[derive(Deserialize)]
pub struct LanguageQuery {
    pub to: Option<String>,
}

/// The ranges and the checkpoints the trends show.
///
/// The graphs and the table of the values have a filter of their own, so a page
/// carries two of them: the one of the page and the one of the values.
#[derive(Default, Deserialize)]
pub struct TrendQuery {
    pub from: Option<String>,
    pub through: Option<String>,
    pub checkpoint: Option<String>,
    pub values_from: Option<String>,
    pub values_through: Option<String>,
    pub values_checkpoint: Option<String>,
    pub page: Option<String>,
}

/// The page the operator signs in on.
#[derive(Template)]
#[template(path = "sign_in.html")]
struct SignInPage {
    title: String,
    words: Words,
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
    title: String,
    words: Words,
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
    title: String,
    words: Words,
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
    title: String,
    words: Words,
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
    title: String,
    words: Words,
    signed_in: bool,
    operator: String,
    form_token: String,
    message: String,
}

/// The time zone the subject is tracked in, and the local time it shows now.
///
/// The two travel together: the form of a replacement asks for a local time, and it is in
/// the time zone the subject is tracked in.
struct SubjectMoment {
    zone: String,
    local_now: String,
}

/// The days a page covers.
#[derive(Clone, Copy, PartialEq, Eq)]
struct DayRange {
    from: NaiveDate,
    through: NaiveDate,
}

/// The page that pairs a phone with the backend.
#[derive(Template)]
#[template(path = "pairing.html")]
struct PairingPage {
    title: String,
    words: Words,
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
    title: String,
    words: Words,
    signed_in: bool,
    operator: String,
    form_token: String,
    from: String,
    through: String,
    checkpoint_code: String,
    checkpoint_options: Vec<CheckpointOption>,
    values_from: String,
    values_through: String,
    values_checkpoint_code: String,
    values_checkpoint_options: Vec<CheckpointOption>,
    rows: Vec<TrendRow>,
    page: usize,
    pages: usize,
    total: usize,
    previous_href: String,
    next_href: String,
    has_previous: bool,
    has_next: bool,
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
    let words = text::of(&headers);
    html(sign_in_model(&words, String::new(), String::new()))
}

/// Signs the operator in.
async fn sign_in(
    State(state): State<ApiState>,
    headers: HeaderMap,
    form: Result<Form<SignInForm>, FormRejection>,
) -> Response {
    let words = text::of(&headers);
    let form = match form {
        Ok(Form(form)) => form,
        Err(_) => {
            return html_status(
                StatusCode::BAD_REQUEST,
                &sign_in_model(
                    &words,
                    String::new(),
                    words.text.sign_in_form_unreadable.to_string(),
                ),
            )
        }
    };

    if !state.admin_enabled {
        return html_status(
            StatusCode::SERVICE_UNAVAILABLE,
            &sign_in_model(
                &words,
                form.username.clone(),
                words.text.dashboard_closed.to_string(),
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
                    &words,
                    form.username.clone(),
                    words.text.operator_unknown.to_string(),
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
            &sign_in_model(
                &words,
                form.username.clone(),
                words.text.password_wrong.to_string(),
            ),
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
    let words = text::of(&headers);
    let form = match form {
        Ok(Form(form)) => form,
        Err(_) => return error_page(&words, StatusCode::BAD_REQUEST, words.text.form_unreadable),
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

    let words = text::of(&headers);
    let today = state.clock.now().date_naive();
    let mut from = today - Duration::days(DEFAULT_RANGE_DAYS);
    let mut through = today;
    let mut feedback = String::new();

    if let Ok(Query(range)) = query {
        if let Some(value) = range.from {
            match NaiveDate::parse_from_str(&value, "%Y-%m-%d") {
                Ok(date) => from = date,
                Err(_) => feedback = words.text.start_date_not_a_date(&value),
            }
        }
        if let Some(value) = range.through {
            match NaiveDate::parse_from_str(&value, "%Y-%m-%d") {
                Ok(date) => through = date,
                Err(_) => feedback = words.text.end_date_not_a_date(&value),
            }
        }
    }

    let review = Review::new(state.review.clone());
    let conflicts = match review.list_conflicts(from, through).await {
        Ok(conflicts) => conflicts,
        Err(ReviewError::InvalidRequest(detail)) => {
            feedback = words.text.range_not_usable(&detail);
            Vec::new()
        }
        Err(failure) => return review_failure(failure),
    };

    let rows = conflicts
        .into_iter()
        .map(|conflict| PendingRow {
            record_id: conflict.checkpoint_record_id.to_string(),
            tracking_date: conflict.tracking_date.to_string(),
            checkpoint_label: checkpoint_label(words.text, conflict.checkpoint_id),
            versions: conflict
                .versions
                .iter()
                .map(|version| PendingVersion {
                    source_label: version.device_label.clone(),
                    spo2: words.text.percent(version.measurement.spo2().percent()),
                    heart_rate: words
                        .text
                        .beats(version.measurement.heart_rate().beats_per_minute()),
                })
                .collect(),
        })
        .collect::<Vec<_>>();

    let operator = operator_label(&state, &session).await;
    let model = PendingPage {
        title: words.text.title_pending.to_string(),
        words,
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
    let words = text::of(&headers);
    let session = match admin::session_of(&state, &headers).await {
        Ok(session) => session,
        Err(refusal) if refusal.status() == StatusCode::UNAUTHORIZED => {
            return redirect(StatusCode::SEE_OTHER, "/dashboard/sign-in")
        }
        Err(refusal) => return refusal,
    };

    let id = match Uuid::parse_str(&record_id) {
        Ok(id) => id,
        Err(_) => return error_page(&words, StatusCode::NOT_FOUND, words.text.checkpoint_unknown),
    };

    let result = match query {
        Ok(Query(query)) => result_message(words.text, query.result.as_deref()),
        Err(_) => String::new(),
    };

    render_checkpoint(
        &state,
        &session,
        &words,
        id,
        result,
        String::new(),
        StatusCode::OK,
    )
    .await
}

/// Records the decision of the operator.
async fn decide(
    State(state): State<ApiState>,
    Path(record_id): Path<String>,
    headers: HeaderMap,
    method: Method,
    form: Result<Form<DecisionForm>, FormRejection>,
) -> Response {
    let words = text::of(&headers);
    let form = match form {
        Ok(Form(form)) => form,
        Err(_) => {
            return error_page(
                &words,
                StatusCode::BAD_REQUEST,
                words.text.decision_form_unreadable,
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
        Err(_) => return error_page(&words, StatusCode::NOT_FOUND, words.text.checkpoint_unknown),
    };

    let version = match parse_version_token(&form.expected_review_version) {
        Some(version) => version,
        None => {
            return render_checkpoint(
                &state,
                &session,
                &words,
                id,
                String::new(),
                words.text.review_version_unknown.to_string(),
                StatusCode::BAD_REQUEST,
            )
            .await
        }
    };

    let selection = match selection_of(&form, words.text) {
        Ok(selection) => selection,
        Err(detail) => {
            return render_checkpoint(
                &state,
                &session,
                &words,
                id,
                String::new(),
                detail,
                StatusCode::BAD_REQUEST,
            )
            .await
        }
    };

    let reviewer = match reviewer_of(&state, &session, &words).await {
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
            let (status, feedback) = review_feedback(failure, words.text);
            render_checkpoint(
                &state,
                &session,
                &words,
                id,
                String::new(),
                feedback,
                status,
            )
            .await
        }
    }
}

/// The page that asks the operator to confirm a discard.
async fn discard_page(
    State(state): State<ApiState>,
    Path(record_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let words = text::of(&headers);
    let session = match admin::session_of(&state, &headers).await {
        Ok(session) => session,
        Err(refusal) if refusal.status() == StatusCode::UNAUTHORIZED => {
            return redirect(StatusCode::SEE_OTHER, "/dashboard/sign-in")
        }
        Err(refusal) => return refusal,
    };

    let id = match Uuid::parse_str(&record_id) {
        Ok(id) => id,
        Err(_) => return error_page(&words, StatusCode::NOT_FOUND, words.text.checkpoint_unknown),
    };

    render_discard(&state, &session, &words, id, String::new(), StatusCode::OK).await
}

/// Discards the readings of a checkpoint.
async fn discard(
    State(state): State<ApiState>,
    Path(record_id): Path<String>,
    headers: HeaderMap,
    method: Method,
    form: Result<Form<DiscardForm>, FormRejection>,
) -> Response {
    let words = text::of(&headers);
    let form = match form {
        Ok(Form(form)) => form,
        Err(_) => {
            return error_page(
                &words,
                StatusCode::BAD_REQUEST,
                words.text.discard_form_unreadable,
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
        Err(_) => return error_page(&words, StatusCode::NOT_FOUND, words.text.checkpoint_unknown),
    };

    let version = match parse_version_token(&form.expected_review_version) {
        Some(version) => version,
        None => {
            return render_discard(
                &state,
                &session,
                &words,
                id,
                words.text.review_version_unknown.to_string(),
                StatusCode::BAD_REQUEST,
            )
            .await
        }
    };

    let reviewer = match reviewer_of(&state, &session, &words).await {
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
            let (status, feedback) = review_feedback(failure, words.text);
            render_discard(&state, &session, &words, id, feedback, status).await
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
/// The graphs cover the range of the page. The table of the values carries a filter of
/// its own, so the operator can narrow the table to one checkpoint or to a few days
/// without losing the graphs.
async fn trends_page(
    State(state): State<ApiState>,
    headers: HeaderMap,
    query: Result<Query<TrendQuery>, QueryRejection>,
) -> Response {
    let words = text::of(&headers);
    let session = match admin::session_of(&state, &headers).await {
        Ok(session) => session,
        Err(refusal) if refusal.status() == StatusCode::UNAUTHORIZED => {
            return redirect(StatusCode::SEE_OTHER, "/dashboard/sign-in")
        }
        Err(refusal) => return refusal,
    };

    let today = state.clock.now().date_naive();
    let query = query.map(|Query(query)| query).unwrap_or_default();
    let defaults = Filter {
        range: DayRange {
            from: today - Duration::days(DEFAULT_TREND_DAYS),
            through: today,
        },
        checkpoint: None,
    };

    let (graph, graph_feedback) = filter_of(
        words.text,
        FilterInput {
            from: query.from.as_deref(),
            through: query.through.as_deref(),
            checkpoint: query.checkpoint.as_deref(),
        },
        defaults,
    );
    let (values, values_feedback) = filter_of(
        words.text,
        FilterInput {
            from: query.values_from.as_deref(),
            through: query.values_through.as_deref(),
            checkpoint: query.values_checkpoint.as_deref(),
        },
        graph,
    );
    let mut feedback = if values_feedback.is_empty() {
        graph_feedback
    } else {
        values_feedback
    };

    let trends = Trends::new(state.review.clone());
    let points = match trends
        .query(graph.range.from, graph.range.through, graph.checkpoint)
        .await
    {
        Ok(points) => points,
        Err(TrendError::InvalidRequest(detail)) => {
            feedback = words.text.range_not_usable(&detail);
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
    let values_points = if values == graph {
        points.clone()
    } else {
        match trends
            .query(values.range.from, values.range.through, values.checkpoint)
            .await
        {
            Ok(points) => points,
            Err(TrendError::InvalidRequest(detail)) => {
                feedback = words.text.range_not_usable(&detail);
                Vec::new()
            }
            Err(TrendError::Storage(failure)) => {
                return problem(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "temporarily_unavailable",
                    Some(failure.reason),
                )
            }
        }
    };

    let page = query
        .page
        .as_deref()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(1);

    let operator = operator_label(&state, &session).await;
    let model = trends_model(TrendsView {
        points: &points,
        filter: graph,
        values_points: &values_points,
        values,
        page,
        session: &session,
        words: &words,
        operator,
        feedback,
    });
    html(model)
}

/// The page that hands a pairing code to a phone.
///
/// The code is short-lived and can be used once, so the page issues a fresh one
/// every time it is opened.
async fn pairing_page(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    let words = text::of(&headers);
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
        title: words.text.title_pairing.to_string(),
        words,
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

/// A range of days and one checkpoint: what a form of the page asks for.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Filter {
    range: DayRange,
    checkpoint: Option<CheckpointId>,
}

impl Filter {
    /// The code of the checkpoint, as the forms of the page carry it.
    fn checkpoint_code(&self) -> &'static str {
        match self.checkpoint {
            Some(checkpoint) => checkpoint.code(),
            None => ALL_CHECKPOINTS,
        }
    }
}

/// The fields of one filter form, as the browser sends them.
struct FilterInput<'a> {
    from: Option<&'a str>,
    through: Option<&'a str>,
    checkpoint: Option<&'a str>,
}

/// Reads the filter of one form, falling back to the defaults of the page.
///
/// A value the page cannot read leaves that end of the filter at its default and
/// returns the note that explains why.
fn filter_of(text: &Text, input: FilterInput<'_>, defaults: Filter) -> (Filter, String) {
    let mut filter = defaults;
    let mut feedback = String::new();

    if let Some(value) = input.from {
        match NaiveDate::parse_from_str(value, "%Y-%m-%d") {
            Ok(date) => filter.range.from = date,
            Err(_) => feedback = text.start_date_not_a_date(value),
        }
    }
    if let Some(value) = input.through {
        match NaiveDate::parse_from_str(value, "%Y-%m-%d") {
            Ok(date) => filter.range.through = date,
            Err(_) => feedback = text.end_date_not_a_date(value),
        }
    }
    if let Some(value) = input.checkpoint {
        if value == ALL_CHECKPOINTS {
            filter.checkpoint = None;
        } else {
            match CheckpointId::from_code(value) {
                Some(id) => filter.checkpoint = Some(id),
                None => feedback = text.checkpoint_not_known(value),
            }
        }
    }

    if filter.range.through < filter.range.from {
        feedback = text.range_reversed.to_string();
        filter.range = defaults.range;
    }
    if (filter.range.through - filter.range.from).num_days() >= MAXIMUM_RANGE_DAYS {
        feedback = text.range_shortened(MAXIMUM_RANGE_DAYS);
        filter.range.through = filter.range.from + Duration::days(MAXIMUM_RANGE_DAYS - 1);
    }

    (filter, feedback)
}

/// The material of the page with the trends.
struct TrendsView<'a> {
    /// The points of the graphs.
    points: &'a [TrendPoint],
    /// The range and the checkpoint of the graphs.
    filter: Filter,
    /// The points of the table of the values.
    values_points: &'a [TrendPoint],
    /// The range and the checkpoint of the table.
    values: Filter,
    /// The page of the table the operator asks for, before it is clamped.
    page: usize,
    session: &'a AdminSession,
    words: &'a Words,
    operator: String,
    feedback: String,
}

/// The model of the page with the trends.
fn trends_model(view: TrendsView<'_>) -> TrendsPage {
    let words = view.words;
    let DayRange { from, through } = view.filter.range;
    let slots: Vec<CheckpointId> = match view.filter.checkpoint {
        Some(checkpoint) => vec![checkpoint],
        None => CheckpointId::ALL.to_vec(),
    };

    let days = (through - from).num_days() as usize + 1;
    let mut series: Vec<TrendSeries> = slots
        .iter()
        .map(|slot| TrendSeries {
            label: checkpoint_label(words.text, *slot).to_string(),
            spo2: vec![None; days],
            heart_rate: vec![None; days],
            unresolved: Vec::new(),
        })
        .collect();

    for point in view.points {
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

    let table = values_table(
        view.values_points,
        view.values,
        view.filter,
        view.page,
        words.text,
    );

    TrendsPage {
        title: words.text.title_trends.to_string(),
        words: *words,
        signed_in: true,
        operator: view.operator,
        form_token: view.session.form_token.clone(),
        from: from.to_string(),
        through: through.to_string(),
        checkpoint_code: view.filter.checkpoint_code().to_string(),
        checkpoint_options: checkpoint_options(words.text, view.filter.checkpoint),
        values_from: view.values.range.from.to_string(),
        values_through: view.values.range.through.to_string(),
        values_checkpoint_code: view.values.checkpoint_code().to_string(),
        values_checkpoint_options: checkpoint_options(words.text, view.values.checkpoint),
        rows: table.rows,
        page: table.page,
        pages: table.pages,
        total: table.total,
        previous_href: table.previous_href,
        next_href: table.next_href,
        has_previous: table.has_previous,
        has_next: table.has_next,
        chart_data: chart_data(&series, &labels, &dates),
        feedback: view.feedback,
    }
}

/// The options of one filter of the checkpoints.
fn checkpoint_options(text: &Text, selected: Option<CheckpointId>) -> Vec<CheckpointOption> {
    std::iter::once(CheckpointOption {
        code: ALL_CHECKPOINTS.to_string(),
        label: text.every_checkpoint.to_string(),
        selected: selected.is_none(),
    })
    .chain(CheckpointId::ALL.iter().map(|slot| CheckpointOption {
        code: slot.code().to_string(),
        label: checkpoint_label(text, *slot).to_string(),
        selected: selected == Some(*slot),
    }))
    .collect()
}

/// The rows the table of the values shows on one page, and the pages around it.
struct ValuesTable {
    rows: Vec<TrendRow>,
    page: usize,
    pages: usize,
    total: usize,
    previous_href: String,
    next_href: String,
    has_previous: bool,
    has_next: bool,
}

/// One page of the table of the values.
fn values_table(
    points: &[TrendPoint],
    values: Filter,
    graph: Filter,
    page: usize,
    text: &Text,
) -> ValuesTable {
    let total = points.len();
    let pages = if total == 0 {
        1
    } else {
        total.div_ceil(VALUES_PER_PAGE)
    };
    let page = page.clamp(1, pages);
    let first = (page - 1) * VALUES_PER_PAGE;
    let last = (first + VALUES_PER_PAGE).min(total);
    let rows = points
        .get(first..last)
        .unwrap_or(&[])
        .iter()
        .map(|point| trend_row(text, point))
        .collect();

    ValuesTable {
        rows,
        page,
        pages,
        total,
        previous_href: values_href(graph, values, page.saturating_sub(1).max(1)),
        next_href: values_href(graph, values, (page + 1).min(pages)),
        has_previous: page > 1,
        has_next: page < pages,
    }
}

/// The address of one page of the values, which keeps both filters.
fn values_href(graph: Filter, values: Filter, page: usize) -> String {
    format!(
        "/dashboard/trends?from={}&through={}&checkpoint={}&values_from={}&values_through={}&values_checkpoint={}&page={page}#values-heading",
        graph.range.from,
        graph.range.through,
        graph.checkpoint_code(),
        values.range.from,
        values.range.through,
        values.checkpoint_code(),
    )
}

/// One row of the table of the values.
fn trend_row(text: &Text, point: &TrendPoint) -> TrendRow {
    let (spo2, heart_rate, measured_at, source, status) = describe(text, &point.outcome);
    TrendRow {
        tracking_date: point.tracking_date.to_string(),
        checkpoint_label: checkpoint_label(text, point.checkpoint_id).to_string(),
        spo2,
        heart_rate,
        measured_at,
        source,
        status,
    }
}

/// The values of one outcome, in words.
fn describe(text: &Text, outcome: &CheckpointOutcome) -> (String, String, String, String, String) {
    match outcome {
        CheckpointOutcome::Accepted(accepted) => {
            let measurement = accepted.measurement();
            (
                text.percent(measurement.spo2().percent()),
                text.beats(measurement.heart_rate().beats_per_minute()),
                format_measurement(*measurement),
                match accepted.source() {
                    AcceptedSource::Device => text.source_of_phone.to_string(),
                    AcceptedSource::Manual => text.source_manual.to_string(),
                },
                text.outcome_accepted.to_string(),
            )
        }
        CheckpointOutcome::NeedsReview => (
            "—".to_string(),
            "—".to_string(),
            "—".to_string(),
            text.source_phone_short.to_string(),
            text.outcome_waiting.to_string(),
        ),
        CheckpointOutcome::Discarded => (
            "—".to_string(),
            "—".to_string(),
            "—".to_string(),
            text.source_phone_short.to_string(),
            text.outcome_discarded.to_string(),
        ),
        CheckpointOutcome::Missing => (
            "—".to_string(),
            "—".to_string(),
            "—".to_string(),
            "—".to_string(),
            text.outcome_missing.to_string(),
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
async fn unknown_page(headers: HeaderMap) -> Response {
    let words = text::of(&headers);
    error_page(&words, StatusCode::NOT_FOUND, words.text.page_unknown)
}

/// Renders the page of a checkpoint.
async fn render_checkpoint(
    state: &ApiState,
    session: &AdminSession,
    words: &Words,
    id: Uuid,
    result: String,
    feedback: String,
    status: StatusCode,
) -> Response {
    let review = Review::new(state.review.clone());
    let view = match review.load_checkpoint(id).await {
        Ok(view) => view,
        Err(ReviewError::NotFound) => {
            return error_page(words, StatusCode::NOT_FOUND, words.text.checkpoint_unknown)
        }
        Err(failure) => return review_failure(failure),
    };

    let operator = operator_label(state, session).await;
    let zone = subject_zone(state).await;
    let moment = SubjectMoment {
        local_now: local_now(state, &zone),
        zone,
    };
    let model = checkpoint_model(&view, session, words, operator, moment, result, feedback);
    html_status(status, &model)
}

/// Renders the page that confirms a discard.
async fn render_discard(
    state: &ApiState,
    session: &AdminSession,
    words: &Words,
    id: Uuid,
    feedback: String,
    status: StatusCode,
) -> Response {
    let review = Review::new(state.review.clone());
    let view = match review.load_checkpoint(id).await {
        Ok(view) => view,
        Err(ReviewError::NotFound) => {
            return error_page(words, StatusCode::NOT_FOUND, words.text.checkpoint_unknown)
        }
        Err(failure) => return review_failure(failure),
    };

    let operator = operator_label(state, session).await;
    let model = DiscardPage {
        title: words.text.title_discard.to_string(),
        words: *words,
        signed_in: true,
        operator,
        form_token: session.form_token.clone(),
        record_id: view.checkpoint_record_id.to_string(),
        tracking_date: view.tracking_date.to_string(),
        checkpoint_id: view.checkpoint_id.code(),
        checkpoint_label: checkpoint_label(words.text, view.checkpoint_id),
        review_version: view.review_version.clone(),
        candidate_count: view.candidates.len(),
        candidates: view
            .candidates
            .iter()
            .map(|candidate| candidate_row(words.text, candidate))
            .collect(),
        feedback,
    };
    html_status(status, &model)
}

/// The model of the page of a checkpoint.
fn checkpoint_model(
    view: &CheckpointView,
    session: &AdminSession,
    words: &Words,
    operator: String,
    moment: SubjectMoment,
    result: String,
    feedback: String,
) -> CheckpointPage {
    let kept = kept_candidate(view);
    let versions = versions(view, kept);
    let fields = comparison(words.text, view);

    let decisions = view
        .decisions
        .iter()
        .map(|decision| DecisionRow {
            decided_at: format_moment(decision.decided_at),
            reviewer_label: decision.reviewer_label.clone(),
            action_label: action_label(words.text, decision),
            details: decision_details(words.text, decision, view),
            reviewed_version: decision.reviewed_version.clone(),
        })
        .collect();

    CheckpointPage {
        title: words.text.title_checkpoint.to_string(),
        words: *words,
        signed_in: true,
        operator,
        form_token: session.form_token.clone(),
        record_id: view.checkpoint_record_id.to_string(),
        tracking_date: view.tracking_date.to_string(),
        checkpoint_id: view.checkpoint_id.code(),
        checkpoint_label: checkpoint_label(words.text, view.checkpoint_id),
        review_version: view.review_version.clone(),
        status_label: status_label(words.text, view.outcome.status),
        needs_review: view.outcome.status == OutcomeStatus::NeedsReview,
        source_label: source_label(words.text, view.outcome.source),
        has_accepted: view.outcome.measurement.is_some(),
        accepted_spo2: view
            .outcome
            .measurement
            .as_ref()
            .map(|reading| words.text.percent(reading.spo2().percent()))
            .unwrap_or_default(),
        accepted_heart_rate: view
            .outcome
            .measurement
            .as_ref()
            .map(|reading| words.text.beats(reading.heart_rate().beats_per_minute()))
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
        discarded: view
            .discarded
            .iter()
            .map(|measurement| reading_row(words.text, measurement))
            .collect(),
        zone: moment.zone,
        default_local: moment.local_now,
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
fn comparison(text: &Text, view: &CheckpointView) -> Vec<CompareField> {
    vec![
        compare_field(
            text.field_saturation,
            Some(ReadingField::Saturation),
            view,
            |candidate| {
                (
                    text.percent(candidate.measurement.spo2().percent()),
                    String::new(),
                )
            },
        ),
        compare_field(
            text.field_heart_rate,
            Some(ReadingField::HeartRate),
            view,
            |candidate| {
                (
                    text.beats(candidate.measurement.heart_rate().beats_per_minute()),
                    String::new(),
                )
            },
        ),
        compare_field(
            text.field_measured_at,
            Some(ReadingField::Instant),
            view,
            |candidate| {
                (
                    format_moment(candidate.measurement.measured_at()),
                    format_measurement(candidate.measurement),
                )
            },
        ),
        compare_field(text.field_received_at, None, view, |candidate| {
            (format_moment(candidate.recorded_at), String::new())
        }),
        compare_field(text.field_revision, None, view, |candidate| {
            (candidate.revision.to_string(), String::new())
        }),
    ]
}

/// One field of the comparison, with the value of every version.
fn compare_field(
    label: &'static str,
    field: Option<ReadingField>,
    view: &CheckpointView,
    value: impl Fn(&CandidateView) -> (String, String),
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
fn candidate_row(text: &Text, candidate: &CandidateView) -> CandidateRow {
    CandidateRow {
        source_label: candidate.device_label.clone(),
        spo2: text.percent(candidate.measurement.spo2().percent()),
        heart_rate: text.beats(candidate.measurement.heart_rate().beats_per_minute()),
        measured_at: format_measurement(candidate.measurement),
    }
}

/// The model of one measurement of the history.
fn reading_row(text: &Text, measurement: &Measurement) -> ReadingRow {
    ReadingRow {
        spo2: text.percent(measurement.spo2().percent()),
        heart_rate: text.beats(measurement.heart_rate().beats_per_minute()),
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
fn action_label(text: &Text, decision: &crate::application::review::DecisionView) -> &'static str {
    match decision.selection {
        SelectionView::KeepCandidate { .. } => text.action_kept_one,
        SelectionView::DiscardAll => text.action_discarded_all,
        SelectionView::EnterReplacement { .. } => text.action_replacement,
    }
}

/// What a decision did, in words.
fn decision_details(
    text: &Text,
    decision: &crate::application::review::DecisionView,
    view: &CheckpointView,
) -> String {
    match &decision.selection {
        SelectionView::KeepCandidate { candidate_id } => match view
            .candidates
            .iter()
            .find(|candidate| candidate.candidate_id == *candidate_id)
        {
            Some(candidate) => text.decision_kept(
                &candidate.device_label,
                &text.percent(candidate.measurement.spo2().percent()),
                &text.beats(candidate.measurement.heart_rate().beats_per_minute()),
                &format_measurement(candidate.measurement),
            ),
            None => text.decision_kept_short.to_string(),
        },
        SelectionView::DiscardAll => text.decision_discarded(view.candidates.len()),
        SelectionView::EnterReplacement { measurement } => text.decision_entered(
            &text.percent(measurement.spo2().percent()),
            &text.beats(measurement.heart_rate().beats_per_minute()),
            &format_measurement(*measurement),
        ),
    }
}

/// The name of the state of a checkpoint.
fn status_label(text: &Text, status: OutcomeStatus) -> &'static str {
    match status {
        OutcomeStatus::Missing => text.status_missing,
        OutcomeStatus::Accepted => text.status_accepted,
        OutcomeStatus::NeedsReview => text.status_needs_review,
        OutcomeStatus::Discarded => text.status_discarded,
    }
}

/// The name of the source of an accepted reading.
fn source_label(text: &Text, source: Option<AcceptedSource>) -> String {
    match source {
        Some(AcceptedSource::Device) => text.source_of_phone.to_string(),
        Some(AcceptedSource::Manual) => text.source_manual.to_string(),
        None => String::new(),
    }
}

/// The name of a checkpoint of a tracking day.
fn checkpoint_label(text: &Text, checkpoint_id: CheckpointId) -> &'static str {
    match checkpoint_id {
        CheckpointId::MorningQuiet => text.checkpoint_morning_quiet,
        CheckpointId::Lunchtime => text.checkpoint_lunchtime,
        CheckpointId::Movement => text.checkpoint_movement,
        CheckpointId::SleepTime => text.checkpoint_sleep_time,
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
fn selection_of(form: &DecisionForm, text: &Text) -> Result<SelectionRequest, String> {
    match form.action.as_str() {
        "keep_candidate" => {
            let candidate_id = form
                .candidate_id
                .as_deref()
                .ok_or(text.keep_missing.to_string())?;
            let candidate_id =
                Uuid::parse_str(candidate_id).map_err(|_| text.keep_unknown.to_string())?;
            Ok(SelectionRequest::KeepCandidate { candidate_id })
        }
        "enter_replacement" => Ok(SelectionRequest::EnterReplacement {
            measurement: measurement_of(form, text)?,
        }),
        action => Err(text.action_unknown(action)),
    }
}

/// The measurement the operator entered, read from the form.
///
/// The moment is entered in the time zone of the reading, and the offset of that zone at
/// that moment belongs to the measurement, so the domain can check the two.
fn measurement_of(form: &DecisionForm, text: &Text) -> Result<MeasurementRequest, String> {
    let spo2 = form
        .spo2_percent
        .as_deref()
        .ok_or(text.saturation_missing.to_string())?
        .parse::<f64>()
        .map_err(|_| text.saturation_not_a_number.to_string())?;
    let heart_rate = form
        .heart_rate_bpm
        .as_deref()
        .ok_or(text.heart_rate_missing.to_string())?
        .parse::<i64>()
        .map_err(|_| text.heart_rate_not_a_number.to_string())?;
    let local = form
        .measured_at
        .as_deref()
        .ok_or(text.moment_missing.to_string())?;
    let local = NaiveDateTime::parse_from_str(local, "%Y-%m-%dT%H:%M")
        .map_err(|_| text.moment_not_a_date_time.to_string())?;
    let zone_name = form
        .entered_time_zone
        .as_deref()
        .ok_or(text.zone_missing.to_string())?;
    let zone: Tz = zone_name
        .parse()
        .map_err(|_| text.zone_not_known(zone_name))?;

    let measured_at = match zone.from_local_datetime(&local) {
        LocalResult::Single(moment) => moment.with_timezone(&Utc),
        LocalResult::Ambiguous(moment, _) => moment.with_timezone(&Utc),
        LocalResult::None => return Err(text.moment_not_in_zone(&local.to_string(), zone_name)),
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
fn result_message(text: &Text, result: Option<&str>) -> String {
    match result {
        Some("kept") => text.result_kept.to_string(),
        Some("replaced") => text.result_replaced.to_string(),
        Some("discarded") => text.result_discarded.to_string(),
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
async fn reviewer_of(
    state: &ApiState,
    session: &AdminSession,
    words: &Words,
) -> Result<Reviewer, Response> {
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
            words,
            StatusCode::UNAUTHORIZED,
            words.text.operator_session_unknown,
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
fn sign_in_model(words: &Words, username: String, feedback: String) -> SignInPage {
    SignInPage {
        title: words.text.title_sign_in.to_string(),
        words: *words,
        signed_in: false,
        operator: String::new(),
        form_token: String::new(),
        username,
        feedback,
    }
}

/// The page that answers a failure of the review.
fn error_page(words: &Words, status: StatusCode, message: &str) -> Response {
    let model = ErrorPage {
        title: words.text.title_error.to_string(),
        words: *words,
        signed_in: false,
        operator: String::new(),
        form_token: String::new(),
        message: message.to_string(),
    };
    html_status(status, &model)
}

/// The feedback of a failure of the review, for the operator.
fn review_feedback(failure: ReviewError, text: &Text) -> (StatusCode, String) {
    match failure {
        ReviewError::Stale => (StatusCode::CONFLICT, text.stale_feedback.to_string()),
        ReviewError::NotInReview => (StatusCode::CONFLICT, text.not_in_review.to_string()),
        ReviewError::InvalidRequest(detail) => (StatusCode::BAD_REQUEST, detail),
        ReviewError::NotFound => (StatusCode::NOT_FOUND, text.checkpoint_unknown.to_string()),
        ReviewError::Storage(failure) => (StatusCode::SERVICE_UNAVAILABLE, failure.reason),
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

/// Remembers the language the operator chooses, and returns to the page it came from.
async fn language_switch(
    headers: HeaderMap,
    query: Result<Query<LanguageQuery>, QueryRejection>,
) -> Response {
    let choice = match query {
        Ok(Query(query)) => query.to.unwrap_or_default(),
        Err(_) => String::new(),
    };
    let mut response = redirect(StatusCode::SEE_OTHER, &return_path(&headers));
    response.headers_mut().insert(
        header::SET_COOKIE,
        text::language_cookie(&choice).parse().unwrap(),
    );
    response
}

/// The page the switch returns to: the page of the dashboard that the operator left.
///
/// The referer of a link is the page it stands on. Only a path of this dashboard is taken,
/// so the switch cannot be turned into a redirect to another site.
fn return_path(headers: &HeaderMap) -> String {
    const FALLBACK: &str = "/dashboard/review";

    let Some(referer) = headers
        .get(header::REFERER)
        .and_then(|value| value.to_str().ok())
    else {
        return FALLBACK.to_string();
    };
    let path = match referer.split_once("://") {
        Some((_, rest)) => match rest.find('/') {
            Some(index) => &rest[index..],
            None => return FALLBACK.to_string(),
        },
        None => referer,
    };
    let path = path.split(['?', '#']).next().unwrap_or(path);
    if path.starts_with("/dashboard/") && !path.contains("//") {
        path.to_string()
    } else {
        FALLBACK.to_string()
    }
}
