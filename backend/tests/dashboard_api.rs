//! The pages of the operator dashboard.
//!
//! The tests drive the dashboard the way an operator does: they sign in with the form,
//! walk to the checkpoint that waits for a decision and resolve it with one of the
//! three actions.

use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use axum::Router;
use sqlx::SqlitePool;
use tower::ServiceExt;

use spo2_tracker_backend::adapters::http::{api_router, dashboard, ApiState};
use spo2_tracker_backend::adapters::persistence::devices::SqliteDeviceStore;
use spo2_tracker_backend::adapters::persistence::identity::SqliteIdentityStore;
use spo2_tracker_backend::adapters::persistence::ingestion::SqliteIngestionStore;
use spo2_tracker_backend::adapters::persistence::review::SqliteReviewStore;
use spo2_tracker_backend::adapters::persistence::sessions::SqliteSessionStore;
use spo2_tracker_backend::adapters::persistence::Store;
use spo2_tracker_backend::application::auth;
use spo2_tracker_backend::application::ports::{
    Clock, DeviceStore, IdentityStore, SessionStore, StoredIdentity, StoredOperator, StoredSubject,
    SystemClock,
};

const PASSWORD: &str = "correct horse battery";
const USERNAME: &str = "operator";
const FINGERPRINT: &str = "RBNvo1WzZ4oRRq0W9-hknpT7T8If536DEMBg9hyq_4o";
const FIRST_READING: &str = "30000000-0000-4000-8000-000000000001";
const SECOND_READING: &str = "30000000-0000-4000-8000-000000000002";
const THIRD_READING: &str = "30000000-0000-4000-8000-000000000003";
const TRACKING_DATE: &str = "2026-12-06";

/// The service with the dashboard and the versioned API.
async fn harness() -> (Router, SqlitePool) {
    let store = Store::open_in_memory().await.expect("the migrations apply");
    let pool = store.pool().clone();
    let app = app_with(store).await;
    (app, pool)
}

/// The service on the given store.
async fn app_with(store: Store) -> Router {
    let sessions = SqliteSessionStore::new(store.pool().clone());
    let identities = SqliteIdentityStore::new(store.pool().clone());
    let devices = SqliteDeviceStore::new(store.pool().clone());
    let now = SystemClock.now();

    sessions
        .save_operator(StoredOperator {
            id: "primary".to_string(),
            username: USERNAME.to_string(),
            password_hash: auth::hash_password(PASSWORD).expect("the password is long enough"),
            updated_at: now,
        })
        .await
        .expect("the operator is stored");

    identities
        .save_identity(StoredIdentity {
            instance_id: "instance-1".to_string(),
            private_key_pem: "not-a-real-key".to_string(),
            created_at: now,
        })
        .await
        .expect("the identity is stored");

    devices
        .save_subject(StoredSubject {
            id: "10000000-0000-4000-8000-000000000001".to_string(),
            tracking_time_zone: "Asia/Shanghai".to_string(),
            created_at: now,
        })
        .await
        .expect("the subject is stored");

    let state = ApiState {
        sessions: Arc::new(sessions),
        identities: Arc::new(identities),
        devices: Arc::new(devices),
        ingestion: Arc::new(SqliteIngestionStore::new(store.pool().clone())),
        review: Arc::new(SqliteReviewStore::new(store.pool().clone())),
        endpoint: "https://192.168.1.42:8443/api/v1".to_string(),
        server_key_sha256: FINGERPRINT.to_string(),
        admin_enabled: true,
        clock: Arc::new(SystemClock),
    };

    Router::new()
        .nest("/api/v1", api_router(state.clone()))
        .nest("/dashboard", dashboard::router(state))
}

/// Signs in through the versioned API and returns the cookie and the write token.
async fn api_sign_in(app: &Router) -> (String, String) {
    let response = app
        .clone()
        .oneshot(
            Request::post("/api/v1/admin/sessions")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(format!(
                    r#"{{"username":"{USERNAME}","password":"{PASSWORD}"}}"#
                )))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|value| value.to_str().ok())
        .expect("the session cookie is set")
        .split(';')
        .next()
        .expect("the cookie has a name and a value")
        .to_string();

    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    let token = serde_json::from_slice::<serde_json::Value>(&body).unwrap()["csrf_token"]
        .as_str()
        .expect("the body carries the write token")
        .to_string();

    (cookie, token)
}

/// Signs in with the form of the dashboard and returns the session cookie.
async fn dashboard_sign_in(app: &Router) -> String {
    let response = app
        .clone()
        .oneshot(
            Request::post("/dashboard/sign-in")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "username={USERNAME}&password=correct%20horse%20battery"
                )))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        response
            .headers()
            .get(header::LOCATION)
            .and_then(|value| value.to_str().ok()),
        Some("/dashboard/review")
    );

    response
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|value| value.to_str().ok())
        .expect("the session cookie is set")
        .split(';')
        .next()
        .expect("the cookie has a name and a value")
        .to_string()
}

/// Pairs a phone and returns its upload credential.
async fn pair(app: &Router, cookie: &str, token: &str, label: &str) -> String {
    let response = app
        .clone()
        .oneshot(
            Request::post("/api/v1/admin/pairing-codes")
                .header(header::COOKIE, cookie.to_string())
                .header("x-csrf-token", token.to_string())
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    let payload = serde_json::from_slice::<serde_json::Value>(&body).unwrap();
    let code = payload["pairing_code"].as_str().expect("a pairing code");

    let response = app
        .clone()
        .oneshot(
            Request::post("/api/v1/pairing/claims")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(format!(
                    r#"{{"pairing_code":"{code}","device_label":"{label}"}}"#
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    let enrollment = serde_json::from_slice::<serde_json::Value>(&body).unwrap();

    enrollment["upload_token"]
        .as_str()
        .expect("an upload token")
        .to_string()
}

/// One reading revision of a batch.
fn revision(reading_id: &str, revision: u32, spo2: f64, beats: i64) -> serde_json::Value {
    serde_json::json!({
        "reading_id": reading_id,
        "revision": revision,
        "tracking_date": TRACKING_DATE,
        "checkpoint_id": "morning_quiet",
        "measurement": {
            "spo2_percent": spo2,
            "heart_rate_bpm": beats,
            "measured_at": "2026-12-06T00:30:00Z",
            "entered_time_zone": "Asia/Shanghai",
            "entered_offset_minutes": 480
        }
    })
}

/// Uploads a batch with the credential of a phone.
async fn upload(
    app: &Router,
    token: &str,
    readings: Vec<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let body = serde_json::json!({ "readings": readings });
    let response = app
        .clone()
        .oneshot(
            Request::post("/api/v1/reading-batches")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let body = to_bytes(response.into_body(), 8192).await.unwrap();
    let value = serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
    (status, value)
}

/// Two phones that disagree about the same checkpoint.
async fn conflict(app: &Router, cookie: &str, token: &str) -> String {
    let first = pair(app, cookie, token, "Caregiver phone A").await;
    let second = pair(app, cookie, token, "Caregiver phone B").await;

    let (status, _) = upload(app, &first, vec![revision(FIRST_READING, 1, 97.5, 67)]).await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = upload(app, &second, vec![revision(SECOND_READING, 1, 96.5, 67)]).await;
    assert_eq!(status, StatusCode::OK);

    waiting_checkpoint(app, cookie).await
}

/// The checkpoint that waits for a decision.
async fn waiting_checkpoint(app: &Router, cookie: &str) -> String {
    let response = app
        .clone()
        .oneshot(
            Request::get(format!(
                "/api/v1/admin/conflicts?from={TRACKING_DATE}&through={TRACKING_DATE}"
            ))
            .header(header::COOKIE, cookie.to_string())
            .body(Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 8192).await.unwrap();
    let list = serde_json::from_slice::<serde_json::Value>(&body).unwrap();

    list["conflicts"][0]["checkpoint_record_id"]
        .as_str()
        .expect("a checkpoint record")
        .to_string()
}

/// Three phones: two of them agree and the third one stands out.
async fn three_versions(app: &Router, cookie: &str, token: &str) -> String {
    let first = pair(app, cookie, token, "Caregiver phone A").await;
    let second = pair(app, cookie, token, "Caregiver phone B").await;
    let third = pair(app, cookie, token, "Caregiver phone C").await;

    let (status, _) = upload(app, &first, vec![revision(FIRST_READING, 1, 97.5, 67)]).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = upload(app, &second, vec![revision(SECOND_READING, 1, 97.5, 67)]).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = upload(app, &third, vec![revision(THIRD_READING, 1, 96.5, 67)]).await;
    assert_eq!(status, StatusCode::OK);

    waiting_checkpoint(app, cookie).await
}

/// Loads a page of the dashboard.
async fn page(app: &Router, cookie: &str, path: &str) -> (StatusCode, String) {
    let response = app
        .clone()
        .oneshot(
            Request::get(path)
                .header(header::COOKIE, cookie.to_string())
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let body = to_bytes(response.into_body(), 65536).await.unwrap();
    (
        status,
        String::from_utf8(body.to_vec()).expect("the page is text"),
    )
}

/// Sends a form of the dashboard.
async fn post_form(
    app: &Router,
    cookie: &str,
    path: &str,
    fields: &[(&str, &str)],
) -> (StatusCode, String, Option<String>) {
    let body = fields
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join("&");
    let response = app
        .clone()
        .oneshot(
            Request::post(path)
                .header(header::COOKIE, cookie.to_string())
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let location = response
        .headers()
        .get(header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let body = to_bytes(response.into_body(), 65536).await.unwrap();
    (
        status,
        String::from_utf8(body.to_vec()).expect("the page is text"),
        location,
    )
}

/// Reads the values of every radio of a group of a page.
fn radios(html: &str, name: &str) -> Vec<String> {
    let marker = format!("name=\"{name}\" value=\"");
    let mut values = Vec::new();
    let mut rest = html;

    while let Some(start) = rest.find(&marker) {
        rest = &rest[start + marker.len()..];
        let end = rest
            .find('\"')
            .unwrap_or_else(|| panic!("the value of the radio ends"));
        values.push(rest[..end].to_string());
        rest = &rest[end..];
    }

    values
}

/// Reads the cell of the comparison whose value stands out.
fn marked_cell(html: &str) -> Option<String> {
    let marker = "class=\"different\"";
    let start = html.find(marker)? + marker.len();
    let end = start + html[start..].find("</td>")?;
    Some(html[start..end].to_string())
}

/// Reads the value of a hidden field of a page.
fn hidden(html: &str, name: &str) -> String {
    let marker = format!("name=\"{name}\" value=\"");
    let start = html
        .find(&marker)
        .unwrap_or_else(|| panic!("the page carries the field {name}"))
        + marker.len();
    let end = start
        + html[start..]
            .find('\"')
            .unwrap_or_else(|| panic!("the field {name} ends"));
    html[start..end].to_string()
}

#[tokio::test]
async fn an_anonymous_visitor_is_sent_to_the_sign_in_page() {
    let (app, _) = harness().await;

    let response = app
        .clone()
        .oneshot(
            Request::get("/dashboard/review")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        response
            .headers()
            .get(header::LOCATION)
            .and_then(|value| value.to_str().ok()),
        Some("/dashboard/sign-in")
    );
}

#[tokio::test]
async fn a_wrong_password_leaves_the_operator_on_the_sign_in_page() {
    let (app, _) = harness().await;

    let (status, body, _) = post_form(
        &app,
        "",
        "/dashboard/sign-in",
        &[
            ("username", USERNAME),
            ("password", "wrong%20horse%20battery"),
        ],
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(body.contains("The password is wrong."));
}

#[tokio::test]
async fn the_pending_list_names_the_checkpoints_that_wait_for_a_decision() {
    let (app, _) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let record_id = conflict(&app, &api_cookie, &api_token).await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(
        &app,
        &cookie,
        &format!("/dashboard/review?from={TRACKING_DATE}&through={TRACKING_DATE}"),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(TRACKING_DATE), "the tracking date is shown");
    assert!(body.contains("Morning quiet"), "the checkpoint is named");
    assert!(
        body.contains(&format!("/dashboard/review/{record_id}")),
        "the review can be opened"
    );
}

#[tokio::test]
async fn the_checkpoint_page_shows_the_readings_side_by_side() {
    let (app, _) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let record_id = conflict(&app, &api_cookie, &api_token).await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(&app, &cookie, &format!("/dashboard/review/{record_id}")).await;

    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("Caregiver phone A"),
        "the first source is named"
    );
    assert!(
        body.contains("Caregiver phone B"),
        "the second source is named"
    );
    assert!(body.contains("97.5 %"), "the first value is shown");
    assert!(body.contains("96.5 %"), "the second value is shown");
    assert!(body.contains("67 bpm"), "the heart rate is shown");
    assert!(
        body.contains("2026-12-06 08:30:00 (Asia/Shanghai)"),
        "the moment of the reading is shown with its time zone"
    );
    assert!(
        body.contains("Waiting for a decision"),
        "the state of the checkpoint is shown"
    );
}

#[tokio::test]
async fn the_checkpoint_page_lays_out_every_version_side_by_side() {
    let (app, _) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let record_id = conflict(&app, &api_cookie, &api_token).await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(&app, &cookie, &format!("/dashboard/review/{record_id}")).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body.matches("class=\"version\"").count(),
        2,
        "every version has a column of its own"
    );
    assert!(body.contains("Version 1"), "the versions are numbered");
    assert!(body.contains("Version 2"), "the versions are numbered");
    assert!(
        body.contains("Caregiver phone A"),
        "the first source heads its column"
    );
    assert!(
        body.contains("Caregiver phone B"),
        "the second source heads its column"
    );
    assert!(
        body.contains("97.5 %") && body.contains("96.5 %"),
        "the values of both versions stand in the row of the saturation"
    );
    assert!(
        body.contains("the versions disagree"),
        "the field the versions disagree on is marked"
    );
    assert!(
        body.contains("67 bpm"),
        "the heart rate of every version stands in its row"
    );
}

#[tokio::test]
async fn the_operator_picks_one_version_and_resolves_the_conflict() {
    let (app, pool) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let record_id = conflict(&app, &api_cookie, &api_token).await;
    let cookie = dashboard_sign_in(&app).await;

    let (_, body) = page(&app, &cookie, &format!("/dashboard/review/{record_id}")).await;
    let token = hidden(&body, "csrf_token");
    let version = hidden(&body, "expected_review_version");
    let candidates = radios(&body, "candidate_id");
    assert_eq!(candidates.len(), 2, "every version can be picked");

    let (status, _, location) = post_form(
        &app,
        &cookie,
        &format!("/dashboard/review/{record_id}/decide"),
        &[
            ("csrf_token", &token),
            ("expected_review_version", &version),
            ("action", "keep_candidate"),
            ("candidate_id", &candidates[1]),
        ],
    )
    .await;

    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(
        location,
        Some(format!("/dashboard/review/{record_id}?result=kept"))
    );

    let decisions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM review_decisions")
        .fetch_one(&pool)
        .await
        .expect("the decisions can be counted");
    assert_eq!(decisions, 1, "the decision is written down");

    let (_, body) = page(&app, &cookie, &format!("/dashboard/review/{record_id}")).await;
    assert!(
        body.contains("The accepted reading is 96.5 %"),
        "the picked version is the reading of the checkpoint"
    );
    assert!(
        body.contains("Kept the reading of Caregiver phone B"),
        "the history names the version that was picked"
    );
}

#[tokio::test]
async fn the_pending_list_names_the_versions_that_wait() {
    let (app, _) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    conflict(&app, &api_cookie, &api_token).await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(
        &app,
        &cookie,
        &format!("/dashboard/review?from={TRACKING_DATE}&through={TRACKING_DATE}"),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("Caregiver phone A") && body.contains("Caregiver phone B"),
        "the list names the sources of the versions"
    );
    assert!(
        body.contains("97.5 %") && body.contains("96.5 %"),
        "the list shows the values that wait"
    );
}

#[tokio::test]
async fn the_version_that_stands_out_is_marked() {
    let (app, _) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let record_id = three_versions(&app, &api_cookie, &api_token).await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(&app, &cookie, &format!("/dashboard/review/{record_id}")).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body.matches("class=\"version\"").count(),
        3,
        "every version has a column of its own"
    );
    let marked = marked_cell(&body).expect("the version that stands out is marked");
    assert!(
        marked.contains("96.5 %"),
        "the version with the value of its own is the marked one"
    );
    assert!(
        !marked.contains("97.5 %"),
        "the versions that agree are not marked"
    );
}

#[tokio::test]
async fn the_pages_are_reachable_with_the_keyboard() {
    let (app, _) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let record_id = conflict(&app, &api_cookie, &api_token).await;
    let cookie = dashboard_sign_in(&app).await;

    let (_, body) = page(&app, &cookie, &format!("/dashboard/review/{record_id}")).await;

    assert!(
        body.contains("Skip to the main content"),
        "the page starts with a link that skips to the content"
    );
    assert!(
        body.contains("<button type=\"submit\""),
        "the actions are real buttons"
    );
    assert!(
        body.contains("href=\"#main\""),
        "the skip link points at the content"
    );
}

#[tokio::test]
async fn the_operator_keeps_one_reading_from_the_dashboard() {
    let (app, pool) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let record_id = conflict(&app, &api_cookie, &api_token).await;
    let cookie = dashboard_sign_in(&app).await;

    let (_, body) = page(&app, &cookie, &format!("/dashboard/review/{record_id}")).await;
    let token = hidden(&body, "csrf_token");
    let version = hidden(&body, "expected_review_version");
    let candidate = hidden(&body, "candidate_id");

    let (status, _, location) = post_form(
        &app,
        &cookie,
        &format!("/dashboard/review/{record_id}/decide"),
        &[
            ("csrf_token", &token),
            ("expected_review_version", &version),
            ("action", "keep_candidate"),
            ("candidate_id", &candidate),
        ],
    )
    .await;

    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(
        location,
        Some(format!("/dashboard/review/{record_id}?result=kept"))
    );

    let decisions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM review_decisions")
        .fetch_one(&pool)
        .await
        .expect("the decisions can be counted");
    assert_eq!(decisions, 1, "the decision is written down");

    let (_, body) = page(
        &app,
        &cookie,
        &format!("/dashboard/review/{record_id}?result=kept"),
    )
    .await;
    assert!(body.contains("The reading was kept."));
    assert!(body.contains("Accepted"), "the checkpoint is accepted now");
    assert!(
        body.contains("Kept one reading"),
        "the history names the decision"
    );
    assert!(body.contains(USERNAME), "the history names the reviewer");
}

#[tokio::test]
async fn the_operator_enters_a_replacement_from_the_dashboard() {
    let (app, pool) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let record_id = conflict(&app, &api_cookie, &api_token).await;
    let cookie = dashboard_sign_in(&app).await;

    let (_, body) = page(&app, &cookie, &format!("/dashboard/review/{record_id}")).await;
    let token = hidden(&body, "csrf_token");
    let version = hidden(&body, "expected_review_version");

    let (status, _, location) = post_form(
        &app,
        &cookie,
        &format!("/dashboard/review/{record_id}/decide"),
        &[
            ("csrf_token", &token),
            ("expected_review_version", &version),
            ("action", "enter_replacement"),
            ("spo2_percent", "98"),
            ("heart_rate_bpm", "86"),
            ("measured_at", "2026-12-06T08:32"),
            ("entered_time_zone", "Asia%2FShanghai"),
        ],
    )
    .await;

    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(
        location,
        Some(format!("/dashboard/review/{record_id}?result=replaced"))
    );

    let decisions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM review_decisions")
        .fetch_one(&pool)
        .await
        .expect("the decisions can be counted");
    assert_eq!(decisions, 1, "the decision is written down");

    let (_, body) = page(&app, &cookie, &format!("/dashboard/review/{record_id}")).await;
    assert!(
        body.contains("Entered by the operator"),
        "the source is named"
    );
    assert!(body.contains("98 %"), "the replacement is shown");
}

#[tokio::test]
async fn the_discard_asks_first_and_names_the_checkpoint() {
    let (app, pool) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let record_id = conflict(&app, &api_cookie, &api_token).await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(
        &app,
        &cookie,
        &format!("/dashboard/review/{record_id}/discard"),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains(TRACKING_DATE),
        "the confirmation names the tracking date"
    );
    assert!(
        body.contains("morning_quiet"),
        "the confirmation names the checkpoint"
    );
    assert!(body.contains("97.5 %"), "the confirmation names the values");
    assert!(
        body.contains("stay in the history"),
        "the confirmation says that the readings stay visible"
    );

    let decisions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM review_decisions")
        .fetch_one(&pool)
        .await
        .expect("the decisions can be counted");
    assert_eq!(decisions, 0, "the confirmation decides nothing yet");
}

#[tokio::test]
async fn the_discard_keeps_the_received_readings_in_the_history() {
    let (app, pool) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let record_id = conflict(&app, &api_cookie, &api_token).await;
    let cookie = dashboard_sign_in(&app).await;

    let (_, body) = page(
        &app,
        &cookie,
        &format!("/dashboard/review/{record_id}/discard"),
    )
    .await;
    let token = hidden(&body, "csrf_token");
    let version = hidden(&body, "expected_review_version");

    let (status, _, location) = post_form(
        &app,
        &cookie,
        &format!("/dashboard/review/{record_id}/discard"),
        &[
            ("csrf_token", &token),
            ("expected_review_version", &version),
        ],
    )
    .await;

    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(
        location,
        Some(format!("/dashboard/review/{record_id}?result=discarded"))
    );

    let revisions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reading_revisions")
        .fetch_one(&pool)
        .await
        .expect("the revisions can be counted");
    assert_eq!(revisions, 2, "the submitted readings are kept");

    let (_, body) = page(&app, &cookie, &format!("/dashboard/review/{record_id}")).await;
    assert!(
        body.contains("Discarded, the checkpoint is a gap"),
        "the state of the checkpoint is shown"
    );
    assert!(
        body.contains("97.5 %") && body.contains("96.5 %"),
        "the received readings stay visible in the history"
    );
    assert!(
        body.contains("Discarded every reading"),
        "the history names the decision"
    );
}

#[tokio::test]
async fn a_decision_against_an_outdated_page_is_refused_with_feedback() {
    let (app, pool) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let record_id = conflict(&app, &api_cookie, &api_token).await;
    let cookie = dashboard_sign_in(&app).await;

    let (_, body) = page(&app, &cookie, &format!("/dashboard/review/{record_id}")).await;
    let token = hidden(&body, "csrf_token");
    let version = hidden(&body, "expected_review_version");
    let candidate = hidden(&body, "candidate_id");

    let first = pair(&app, &api_cookie, &api_token, "Caregiver phone C").await;
    let (status, _) = upload(
        &app,
        &first,
        vec![revision(
            "30000000-0000-4000-8000-000000000003",
            1,
            95.5,
            70,
        )],
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body, _) = post_form(
        &app,
        &cookie,
        &format!("/dashboard/review/{record_id}/decide"),
        &[
            ("csrf_token", &token),
            ("expected_review_version", &version),
            ("action", "keep_candidate"),
            ("candidate_id", &candidate),
        ],
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        body.contains("changed while the page was open"),
        "the operator is told that the checkpoint changed"
    );
    assert!(body.contains("97.5 %"), "the readings are shown again");

    let decisions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM review_decisions")
        .fetch_one(&pool)
        .await
        .expect("the decisions can be counted");
    assert_eq!(decisions, 0, "the outdated decision is not written down");
}

#[tokio::test]
async fn a_form_without_the_token_of_the_session_is_refused() {
    let (app, _) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let record_id = conflict(&app, &api_cookie, &api_token).await;
    let cookie = dashboard_sign_in(&app).await;

    let (_, body) = page(&app, &cookie, &format!("/dashboard/review/{record_id}")).await;
    let version = hidden(&body, "expected_review_version");
    let candidate = hidden(&body, "candidate_id");

    let (status, _, _) = post_form(
        &app,
        &cookie,
        &format!("/dashboard/review/{record_id}/decide"),
        &[
            ("csrf_token", "not-the-token"),
            ("expected_review_version", &version),
            ("action", "keep_candidate"),
            ("candidate_id", &candidate),
        ],
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn the_operator_signs_out_again() {
    let (app, _) = harness().await;
    let cookie = dashboard_sign_in(&app).await;

    let (_, body) = page(&app, &cookie, "/dashboard/review").await;
    let token = hidden(&body, "csrf_token");

    let (status, _, location) = post_form(
        &app,
        &cookie,
        "/dashboard/sign-out",
        &[("csrf_token", &token)],
    )
    .await;

    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location, Some("/dashboard/sign-in".to_string()));

    let (status, _) = page(&app, &cookie, "/dashboard/review").await;
    assert_eq!(status, StatusCode::SEE_OTHER, "the session is over");
}

/// Reads the payload of the pairing code out of the page.
fn pairing_payload(html: &str) -> serde_json::Value {
    let marker = "<script type=\"application/json\" id=\"pairing-payload\">";
    let start = html
        .find(marker)
        .unwrap_or_else(|| panic!("the page carries the payload"))
        + marker.len();
    let end = start
        + html[start..]
            .find("</script>")
            .unwrap_or_else(|| panic!("the payload of the page ends"));
    serde_json::from_str(&html[start..end]).expect("the payload of the page is JSON")
}

#[tokio::test]
async fn the_pairing_page_hands_the_payload_of_the_contract_to_a_phone() {
    let (app, _) = harness().await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(&app, &cookie, "/dashboard/pairing").await;

    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("/dashboard/qrcode.js"),
        "the page draws the code with the encoder of the backend"
    );
    assert!(
        body.contains("https://192.168.1.42:8443/api/v1"),
        "the page names the address of the backend"
    );
    assert!(body.contains(FINGERPRINT), "the page names the fingerprint");

    let payload = pairing_payload(&body);
    assert_eq!(payload["version"], 1, "the payload names its version");
    assert_eq!(
        payload["endpoint"], "https://192.168.1.42:8443/api/v1",
        "the payload names the address of the backend"
    );
    assert_eq!(
        payload["server_key_sha256"], FINGERPRINT,
        "the payload names the fingerprint of the key"
    );
    let code = payload["pairing_code"]
        .as_str()
        .expect("the payload carries a code");
    assert!(
        code.len() >= 22,
        "the code has the length the domain accepts"
    );
    assert!(
        payload["expires_at"]
            .as_str()
            .expect("a moment")
            .ends_with('Z'),
        "the payload carries the moment the code expires"
    );
}

#[tokio::test]
async fn a_phone_claims_the_code_of_the_pairing_page() {
    let (app, _) = harness().await;
    let cookie = dashboard_sign_in(&app).await;

    let (_, body) = page(&app, &cookie, "/dashboard/pairing").await;
    let payload = pairing_payload(&body);
    let code = payload["pairing_code"].as_str().expect("a pairing code");

    let response = app
        .clone()
        .oneshot(
            Request::post("/api/v1/pairing/claims")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(format!(
                    r#"{{"pairing_code":"{code}","device_label":"Caregiver phone"}}"#
                )))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::CREATED);
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    let enrollment = serde_json::from_slice::<serde_json::Value>(&body).unwrap();
    assert!(
        enrollment["upload_token"].as_str().is_some(),
        "the phone holds a credential after the claim"
    );
}

#[tokio::test]
async fn every_opening_of_the_pairing_page_hands_a_new_code() {
    let (app, _) = harness().await;
    let cookie = dashboard_sign_in(&app).await;

    let (_, first) = page(&app, &cookie, "/dashboard/pairing").await;
    let (_, second) = page(&app, &cookie, "/dashboard/pairing").await;

    assert_ne!(
        pairing_payload(&first)["pairing_code"],
        pairing_payload(&second)["pairing_code"],
        "the codes of two pages are not the same"
    );
}

#[tokio::test]
async fn the_pairing_page_needs_a_signed_in_operator() {
    let (app, _) = harness().await;

    let response = app
        .clone()
        .oneshot(
            Request::get("/dashboard/pairing")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        response
            .headers()
            .get(header::LOCATION)
            .and_then(|value| value.to_str().ok()),
        Some("/dashboard/sign-in")
    );
}

#[tokio::test]
async fn the_encoder_of_the_qr_codes_ships_with_the_backend() {
    let (app, _) = harness().await;

    let response = app
        .clone()
        .oneshot(
            Request::get("/dashboard/qrcode.js")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("text/javascript; charset=utf-8")
    );
    let body = to_bytes(response.into_body(), 200_000).await.unwrap();
    let body = String::from_utf8(body.to_vec()).expect("the bundle is text");
    assert!(body.contains("createSvgTag"), "the bundle draws a QR code");
}

/// The page of the dashboard that a browser asked for in a language.
async fn page_in(app: &Router, cookie: &str, path: &str, language: &str) -> (StatusCode, String) {
    let response = app
        .clone()
        .oneshot(
            Request::get(path)
                .header(header::COOKIE, cookie.to_string())
                .header(header::ACCEPT_LANGUAGE, language.to_string())
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let body = to_bytes(response.into_body(), 65536).await.unwrap();
    (
        status,
        String::from_utf8(body.to_vec()).expect("the page is text"),
    )
}

/// The answer of the switch of the language.
async fn switch_language(
    app: &Router,
    path: &str,
    referer: &str,
) -> (StatusCode, Option<String>, Option<String>) {
    let response = app
        .clone()
        .oneshot(
            Request::get(path)
                .header(header::REFERER, referer.to_string())
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let header_of = |name: header::HeaderName| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    };
    (
        status,
        header_of(header::LOCATION),
        header_of(header::SET_COOKIE),
    )
}

#[tokio::test]
async fn the_browser_language_chooses_the_words_of_the_page() {
    let (app, _) = harness().await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page_in(
        &app,
        &cookie,
        "/dashboard/review",
        "zh-CN,zh;q=0.9,en;q=0.8",
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("lang=\"zh-Hans\""),
        "the page names its language"
    );
    assert!(
        body.contains("等待决定的检查点"),
        "the heading is in Chinese"
    );
    assert!(
        body.contains("显示该范围"),
        "the controls of the range are in Chinese"
    );
    assert!(body.contains("待复核"), "the navigation is in Chinese");
    assert!(
        body.contains("to=auto\" aria-current=\"true\""),
        "a language of the browser is no choice of the operator"
    );
}

#[tokio::test]
async fn the_operator_chooses_the_language_and_the_pages_keep_it() {
    let (app, _) = harness().await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, location, set_cookie) = switch_language(
        &app,
        "/dashboard/language?to=zh",
        "https://192.168.1.42:8443/dashboard/trends?from=2026-12-01",
    )
    .await;

    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(
        location.as_deref(),
        Some("/dashboard/trends"),
        "the switch returns to the page it came from"
    );
    let set_cookie = set_cookie.expect("the choice is remembered");
    assert!(
        set_cookie.starts_with("tracker_language=zh;"),
        "the cookie carries the choice"
    );
    assert!(
        set_cookie.contains("Path=/dashboard"),
        "the cookie belongs to the dashboard"
    );

    let both = format!("{cookie}; tracker_language=zh");
    let (_, body) = page(&app, &both, "/dashboard/review").await;

    assert!(
        body.contains("待复核"),
        "the next page keeps the chosen language"
    );
    assert!(
        body.contains("lang=\"zh-Hans\""),
        "the next page names its language"
    );
}

#[tokio::test]
async fn the_choice_of_the_operator_beats_the_browser() {
    let (app, _) = harness().await;
    let cookie = dashboard_sign_in(&app).await;
    let both = format!("{cookie}; tracker_language=en");

    let (_, body) = page_in(&app, &both, "/dashboard/review", "zh-CN,zh;q=0.9").await;

    assert!(body.contains("Pending reviews"), "the chosen language wins");
    assert!(
        !body.contains("待复核"),
        "the browser does not override the choice"
    );
}

#[tokio::test]
async fn the_switch_follows_the_browser_again_and_returns_to_the_dashboard() {
    let (app, _) = harness().await;

    let (status, location, set_cookie) = switch_language(
        &app,
        "/dashboard/language?to=auto",
        "https://example.test/phishing",
    )
    .await;

    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(
        location.as_deref(),
        Some("/dashboard/review"),
        "a page of another site is not taken"
    );
    let set_cookie = set_cookie.expect("the switch answers with a cookie");
    assert!(
        set_cookie.contains("Max-Age=0"),
        "the choice is forgotten, so the browser decides again"
    );
}

#[tokio::test]
async fn the_switch_of_the_language_stands_on_the_page_of_the_sign_in() {
    let (app, _) = harness().await;

    let response = app
        .clone()
        .oneshot(
            Request::get("/dashboard/sign-in")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 65536).await.unwrap();
    let body = String::from_utf8(body.to_vec()).expect("the page is text");

    assert!(
        body.contains("Operator name"),
        "a browser without a language gets English"
    );
    assert!(
        body.contains("href=\"/dashboard/language?to=zh\""),
        "the switch offers Chinese before the sign-in"
    );
    assert!(
        body.contains("href=\"/dashboard/language?to=en\""),
        "the switch offers English before the sign-in"
    );
    assert!(
        body.contains("to=auto\" aria-current=\"true\""),
        "a request without a choice follows the browser"
    );
}

/// The rows of the table of the values of a page.
fn values_rows(html: &str) -> Vec<String> {
    let start = html
        .find("id=\"values-heading\"")
        .expect("the values have a heading");
    let page = &html[start..];
    let body = page.find("<tbody>").expect("the table has a body") + "<tbody>".len();
    let end = page
        .find("</tbody>")
        .expect("the table has a body that ends");
    page[body..end]
        .split("<tr>")
        .skip(1)
        .map(|row| row.to_string())
        .collect()
}

/// The data of the graphs of a page.
fn trend_data(html: &str) -> serde_json::Value {
    let marker = "id=\"trend-data\">";
    let start = html.find(marker).expect("the page carries its data") + marker.len();
    let end = start + html[start..].find("</script>").expect("the data ends");
    serde_json::from_str(&html[start..end]).expect("the data is JSON")
}

#[tokio::test]
async fn the_values_are_paged_and_count_the_rows() {
    let (app, _) = harness().await;
    let cookie = dashboard_sign_in(&app).await;

    // The default range covers the fourteen days before today and today itself, so
    // every checkpoint of every one of the fifteen days is sixty rows.
    let (status, body) = page(&app, &cookie, "/dashboard/trends").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(values_rows(&body).len(), 25, "a page holds 25 rows");
    assert!(body.contains("Page 1 of 3"), "the page counts the pages");
    assert!(body.contains("60 rows"), "the page counts the rows");
    assert!(
        body.contains("aria-disabled=\"true\">Previous page"),
        "the first page has no page before it"
    );

    let (status, body) = page(&app, &cookie, "/dashboard/trends?page=2").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(values_rows(&body).len(), 25);
    assert!(body.contains("Page 2 of 3"));

    let (status, body) = page(&app, &cookie, "/dashboard/trends?page=3").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(values_rows(&body).len(), 10, "the last page holds the rest");
    assert!(
        body.contains("aria-disabled=\"true\">Next page"),
        "the last page has no page after it"
    );
}

#[tokio::test]
async fn the_values_can_be_narrowed_to_one_checkpoint() {
    let (app, _) = harness().await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(
        &app,
        &cookie,
        "/dashboard/trends?values_checkpoint=morning_quiet",
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let rows = values_rows(&body);
    assert_eq!(rows.len(), 15, "one checkpoint of every day of the range");
    assert!(
        rows.iter().all(|row| row.contains("Morning quiet")),
        "every row is that checkpoint"
    );
    assert!(
        body.contains("15 rows"),
        "the page counts the rows of the filter"
    );
    assert_eq!(
        trend_data(&body)["series"]
            .as_array()
            .map(|series| series.len()),
        Some(4),
        "the graphs keep every checkpoint"
    );
}

#[tokio::test]
async fn the_values_can_be_narrowed_to_a_range_of_days() {
    let (app, _) = harness().await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(
        &app,
        &cookie,
        "/dashboard/trends?values_from=2026-12-01&values_through=2026-12-02&values_checkpoint=morning_quiet",
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let rows = values_rows(&body);
    assert_eq!(rows.len(), 2, "two days of one checkpoint");
    assert!(rows[0].contains("2026-12-01"));
    assert!(rows[1].contains("2026-12-02"));
    assert_eq!(
        trend_data(&body)["labels"]
            .as_array()
            .map(|list| list.len()),
        Some(15),
        "the graphs keep the range of the page"
    );
}

#[tokio::test]
async fn a_page_of_the_values_keeps_the_filters_of_both_forms() {
    let (app, _) = harness().await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(
        &app,
        &cookie,
        "/dashboard/trends?from=2026-12-01&through=2026-12-13&checkpoint=lunchtime&values_checkpoint=morning_quiet",
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        values_rows(&body).len(),
        13,
        "thirteen days of one checkpoint"
    );
    assert!(body.contains("Page 1 of 1"));

    assert!(
        body.contains("name=\"from\" value=\"2026-12-01\""),
        "the form of the values carries the range of the graphs"
    );
    assert!(
        body.contains("name=\"checkpoint\" value=\"lunchtime\""),
        "the form of the values carries the checkpoint of the graphs"
    );
    assert!(
        body.contains("name=\"values_checkpoint\" value=\"morning_quiet\""),
        "the form of the range carries the filter of the values"
    );

    let data = trend_data(&body);
    assert_eq!(
        data["series"].as_array().map(|series| series.len()),
        Some(1)
    );
    assert_eq!(data["series"][0]["label"].as_str(), Some("Lunchtime"));
}

#[tokio::test]
async fn a_page_of_the_values_that_is_not_a_number_leads_to_a_page_that_exists() {
    let (app, _) = harness().await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(&app, &cookie, "/dashboard/trends?page=seven").await;

    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("Page 1 of 3"),
        "a page that is no number is the first"
    );

    let (status, body) = page(&app, &cookie, "/dashboard/trends?page=99").await;

    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("Page 3 of 3"),
        "a page past the end is the last"
    );
    assert_eq!(values_rows(&body).len(), 10);
}

#[tokio::test]
async fn a_filter_of_the_values_that_is_not_a_date_says_so() {
    let (app, _) = harness().await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(&app, &cookie, "/dashboard/trends?values_from=soon").await;

    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("The start date soon is not a date."),
        "the page explains the value it could not read"
    );
    assert_eq!(values_rows(&body).len(), 25, "the default range stands");
}

#[tokio::test]
async fn the_pages_of_the_values_speak_the_chosen_language() {
    let (app, _) = harness().await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page_in(&app, &cookie, "/dashboard/trends", "zh-CN,zh;q=0.9").await;

    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("上一页"), "the paging is in Chinese");
    assert!(
        body.contains("第 1 页，共 3 页"),
        "the page counts in Chinese"
    );
    assert!(body.contains("共 60 行"), "the rows are counted in Chinese");
    assert!(body.contains("筛选"), "the filter is in Chinese");
}
