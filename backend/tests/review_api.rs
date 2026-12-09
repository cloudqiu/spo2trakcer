//! Reviewing the checkpoints that need a decision.

use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use axum::Router;
use sqlx::SqlitePool;
use tower::ServiceExt;

use spo2_tracker_backend::adapters::http::{api_router, ApiState};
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
const TRACKING_DATE: &str = "2026-12-06";

/// The versioned API with one operator, one identity and one subject.
async fn harness() -> (Router, SqlitePool) {
    let store = Store::open_in_memory().await.expect("the migrations apply");
    let pool = store.pool().clone();
    let app = api_with(store).await;
    (app, pool)
}

/// The versioned API on the given store.
async fn api_with(store: Store) -> Router {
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

    Router::new().nest(
        "/api/v1",
        api_router(ApiState {
            sessions: Arc::new(sessions),
            identities: Arc::new(identities),
            devices: Arc::new(devices),
            ingestion: Arc::new(SqliteIngestionStore::new(store.pool().clone())),
            review: Arc::new(SqliteReviewStore::new(store.pool().clone())),
            endpoint: "https://192.168.1.42:8443/api/v1".to_string(),
            server_key_sha256: FINGERPRINT.to_string(),
            admin_enabled: true,
            clock: Arc::new(SystemClock),
        }),
    )
}

/// Signs in and returns the session cookie and the write token.
async fn sign_in(app: &Router) -> (String, String) {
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
fn revision(reading_id: &str, spo2: f64, beats: i64) -> serde_json::Value {
    serde_json::json!({
        "reading_id": reading_id,
        "revision": 1,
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

/// Lists the checkpoints that wait for a decision.
async fn conflicts(
    app: &Router,
    cookie: &str,
    from: &str,
    through: &str,
) -> (StatusCode, serde_json::Value) {
    let response = app
        .clone()
        .oneshot(
            Request::get(format!(
                "/api/v1/admin/conflicts?from={from}&through={through}"
            ))
            .header(header::COOKIE, cookie.to_string())
            .body(Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let body = to_bytes(response.into_body(), 8192).await.unwrap();
    let value = serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
    (status, value)
}

/// Loads the state of a checkpoint.
async fn checkpoint(
    app: &Router,
    cookie: &str,
    record_id: &str,
) -> (StatusCode, serde_json::Value) {
    let response = app
        .clone()
        .oneshot(
            Request::get(format!("/api/v1/admin/checkpoints/{record_id}"))
                .header(header::COOKIE, cookie.to_string())
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let body = to_bytes(response.into_body(), 16384).await.unwrap();
    let value = serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
    (status, value)
}

/// Records a decision.
async fn decide(
    app: &Router,
    cookie: &str,
    token: &str,
    record_id: &str,
    expected_version: &str,
    selection: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let body = serde_json::json!({
        "expected_review_version": expected_version,
        "selection": selection
    });
    let response = app
        .clone()
        .oneshot(
            Request::post(format!("/api/v1/admin/checkpoints/{record_id}/decisions"))
                .header(header::COOKIE, cookie.to_string())
                .header("x-csrf-token", token.to_string())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let body = to_bytes(response.into_body(), 16384).await.unwrap();
    let value = serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
    (status, value)
}

/// Two phones that disagree about the same checkpoint.
async fn conflict(app: &Router, cookie: &str, token: &str) -> String {
    let first = pair(app, cookie, token, "Caregiver phone A").await;
    let second = pair(app, cookie, token, "Caregiver phone B").await;

    let (status, _) = upload(app, &first, vec![revision(FIRST_READING, 97.5, 67)]).await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = upload(app, &second, vec![revision(SECOND_READING, 96.5, 67)]).await;
    assert_eq!(status, StatusCode::OK);

    let (status, list) = conflicts(app, cookie, TRACKING_DATE, TRACKING_DATE).await;
    assert_eq!(status, StatusCode::OK);
    let record_id = list["conflicts"][0]["checkpoint_record_id"]
        .as_str()
        .expect("a checkpoint record")
        .to_string();
    record_id
}

#[tokio::test]
async fn a_conflicting_checkpoint_waits_for_a_decision() {
    let (app, _) = harness().await;
    let (cookie, token) = sign_in(&app).await;
    let record_id = conflict(&app, &cookie, &token).await;

    let (status, list) = conflicts(&app, &cookie, TRACKING_DATE, TRACKING_DATE).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["conflicts"].as_array().expect("a list").len(), 1);
    assert_eq!(list["conflicts"][0]["candidate_count"], 2);
    assert_eq!(list["conflicts"][0]["checkpoint_id"], "morning_quiet");
    assert_eq!(list["conflicts"][0]["tracking_date"], TRACKING_DATE);

    let (status, view) = checkpoint(&app, &cookie, &record_id).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["outcome"]["status"], "needs_review");
    assert_eq!(view["candidates"].as_array().expect("a list").len(), 2);
    assert_eq!(view["decisions"].as_array().expect("a list").len(), 0);
    assert!(view["review_version"].as_str().is_some());
}

#[tokio::test]
async fn a_checkpoint_without_a_conflict_is_not_listed() {
    let (app, _) = harness().await;
    let (cookie, token) = sign_in(&app).await;
    let upload_token = pair(&app, &cookie, &token, "Caregiver phone A").await;

    let (status, _) = upload(&app, &upload_token, vec![revision(FIRST_READING, 97.5, 67)]).await;
    assert_eq!(status, StatusCode::OK);

    let (status, list) = conflicts(&app, &cookie, TRACKING_DATE, TRACKING_DATE).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["conflicts"].as_array().expect("a list").len(), 0);
}

#[tokio::test]
async fn the_operator_keeps_one_candidate() {
    let (app, pool) = harness().await;
    let (cookie, token) = sign_in(&app).await;
    let record_id = conflict(&app, &cookie, &token).await;

    let (_, view) = checkpoint(&app, &cookie, &record_id).await;
    let version = view["review_version"]
        .as_str()
        .expect("a version")
        .to_string();
    let candidate_id = view["candidates"][0]["candidate_id"]
        .as_str()
        .expect("a candidate")
        .to_string();

    let (status, answer) = decide(
        &app,
        &cookie,
        &token,
        &record_id,
        &version,
        serde_json::json!({ "action": "keep_candidate", "candidate_id": candidate_id }),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(answer["outcome"]["status"], "accepted");
    assert_eq!(answer["outcome"]["source"], "device");
    assert_eq!(answer["decisions"].as_array().expect("a list").len(), 1);
    assert_eq!(
        answer["decisions"][0]["selection"]["action"],
        "keep_candidate"
    );
    assert_eq!(answer["decisions"][0]["reviewer_label"], USERNAME);

    let decisions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM review_decisions")
        .fetch_one(&pool)
        .await
        .expect("the decisions can be counted");
    assert_eq!(decisions, 1, "the decision is written down");
}

#[tokio::test]
async fn the_operator_discards_every_candidate() {
    let (app, pool) = harness().await;
    let (cookie, token) = sign_in(&app).await;
    let record_id = conflict(&app, &cookie, &token).await;

    let (_, view) = checkpoint(&app, &cookie, &record_id).await;
    let version = view["review_version"]
        .as_str()
        .expect("a version")
        .to_string();

    let (status, answer) = decide(
        &app,
        &cookie,
        &token,
        &record_id,
        &version,
        serde_json::json!({ "action": "discard_all" }),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(answer["outcome"]["status"], "discarded");
    assert_eq!(answer["decisions"][0]["selection"]["action"], "discard_all");

    let revisions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reading_revisions")
        .fetch_one(&pool)
        .await
        .expect("the revisions can be counted");
    assert_eq!(revisions, 2, "the submitted revisions are kept");
}

#[tokio::test]
async fn the_operator_enters_a_replacement() {
    let (app, _) = harness().await;
    let (cookie, token) = sign_in(&app).await;
    let record_id = conflict(&app, &cookie, &token).await;

    let (_, view) = checkpoint(&app, &cookie, &record_id).await;
    let version = view["review_version"]
        .as_str()
        .expect("a version")
        .to_string();

    let (status, answer) = decide(
        &app,
        &cookie,
        &token,
        &record_id,
        &version,
        serde_json::json!({
            "action": "enter_replacement",
            "measurement": {
                "spo2_percent": 98,
                "heart_rate_bpm": 86,
                "measured_at": "2026-12-06T00:32:00Z",
                "entered_time_zone": "Asia/Shanghai",
                "entered_offset_minutes": 480
            }
        }),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(answer["outcome"]["status"], "accepted");
    assert_eq!(answer["outcome"]["source"], "manual");
    assert_eq!(
        answer["outcome"]["measurement"]["spo2_percent"].as_f64(),
        Some(98.0)
    );
    assert_eq!(
        answer["decisions"][0]["selection"]["action"],
        "enter_replacement"
    );
}

#[tokio::test]
async fn a_decision_against_an_outdated_view_is_refused() {
    let (app, _) = harness().await;
    let (cookie, token) = sign_in(&app).await;
    let record_id = conflict(&app, &cookie, &token).await;

    let (_, view) = checkpoint(&app, &cookie, &record_id).await;
    let version = view["review_version"]
        .as_str()
        .expect("a version")
        .to_string();
    let candidate_id = view["candidates"][0]["candidate_id"]
        .as_str()
        .expect("a candidate")
        .to_string();
    let selection = serde_json::json!({ "action": "keep_candidate", "candidate_id": candidate_id });

    let (status, _) = decide(
        &app,
        &cookie,
        &token,
        &record_id,
        &version,
        selection.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, problem) = decide(&app, &cookie, &token, &record_id, &version, selection).await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(problem["code"], "stale_review");
    assert!(
        problem["detail"].as_str().is_some(),
        "the reviewer is told to reload"
    );
}

#[tokio::test]
async fn a_new_upload_invalidates_the_view_of_the_reviewer() {
    let (app, _) = harness().await;
    let (cookie, token) = sign_in(&app).await;
    let record_id = conflict(&app, &cookie, &token).await;

    let (_, view) = checkpoint(&app, &cookie, &record_id).await;
    let version = view["review_version"]
        .as_str()
        .expect("a version")
        .to_string();
    let candidate_id = view["candidates"][0]["candidate_id"]
        .as_str()
        .expect("a candidate")
        .to_string();

    // Another phone changes the candidates while the reviewer looks at them.
    let third = pair(&app, &cookie, &token, "Caregiver phone C").await;
    let (status, _) = upload(
        &app,
        &third,
        vec![serde_json::json!({
            "reading_id": "30000000-0000-4000-8000-000000000003",
            "revision": 1,
            "tracking_date": TRACKING_DATE,
            "checkpoint_id": "morning_quiet",
            "measurement": {
                "spo2_percent": 95.5,
                "heart_rate_bpm": 67,
                "measured_at": "2026-12-06T00:30:00Z",
                "entered_time_zone": "Asia/Shanghai",
                "entered_offset_minutes": 480
            }
        })],
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, problem) = decide(
        &app,
        &cookie,
        &token,
        &record_id,
        &version,
        serde_json::json!({ "action": "keep_candidate", "candidate_id": candidate_id }),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(problem["code"], "stale_review");
}

#[tokio::test]
async fn a_decision_on_a_resolved_checkpoint_is_refused() {
    let (app, _) = harness().await;
    let (cookie, token) = sign_in(&app).await;
    let record_id = conflict(&app, &cookie, &token).await;

    let (_, view) = checkpoint(&app, &cookie, &record_id).await;
    let version = view["review_version"]
        .as_str()
        .expect("a version")
        .to_string();
    let candidate_id = view["candidates"][0]["candidate_id"]
        .as_str()
        .expect("a candidate")
        .to_string();

    let (status, _) = decide(
        &app,
        &cookie,
        &token,
        &record_id,
        &version,
        serde_json::json!({ "action": "keep_candidate", "candidate_id": candidate_id }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (_, view) = checkpoint(&app, &cookie, &record_id).await;
    let version = view["review_version"]
        .as_str()
        .expect("a version")
        .to_string();

    let (status, problem) = decide(
        &app,
        &cookie,
        &token,
        &record_id,
        &version,
        serde_json::json!({ "action": "discard_all" }),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(problem["code"], "checkpoint_not_in_review");
}

#[tokio::test]
async fn the_decisions_survive_a_restart() {
    let directory = std::path::Path::new("target").join("review-restart");
    std::fs::create_dir_all(&directory).expect("the test directory is created");
    let path = directory.join(format!("spo2-{}.sqlite3", uuid::Uuid::new_v4()));

    let store = Store::open(&path).await.expect("the database opens");
    let app = api_with(store).await;
    let (cookie, token) = sign_in(&app).await;
    let record_id = conflict(&app, &cookie, &token).await;

    let (_, view) = checkpoint(&app, &cookie, &record_id).await;
    let version = view["review_version"]
        .as_str()
        .expect("a version")
        .to_string();
    let candidate_id = view["candidates"][0]["candidate_id"]
        .as_str()
        .expect("a candidate")
        .to_string();

    let (status, _) = decide(
        &app,
        &cookie,
        &token,
        &record_id,
        &version,
        serde_json::json!({ "action": "keep_candidate", "candidate_id": candidate_id }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    drop(app);

    let store = Store::open(&path).await.expect("the database opens again");
    let app = api_with(store).await;
    let (cookie, _) = sign_in(&app).await;

    let (status, view) = checkpoint(&app, &cookie, &record_id).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["outcome"]["status"], "accepted");
    assert_eq!(view["decisions"].as_array().expect("a list").len(), 1);
    assert_eq!(
        view["decisions"][0]["selection"]["action"],
        "keep_candidate"
    );
}

#[tokio::test]
async fn an_unknown_checkpoint_is_refused() {
    let (app, _) = harness().await;
    let (cookie, _) = sign_in(&app).await;

    let (status, problem) = checkpoint(&app, &cookie, "40000000-0000-4000-8000-000000000009").await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(problem["code"], "not_found");
}

#[tokio::test]
async fn an_unknown_review_version_is_refused() {
    let (app, _) = harness().await;
    let (cookie, token) = sign_in(&app).await;
    let record_id = conflict(&app, &cookie, &token).await;

    let (status, problem) = decide(
        &app,
        &cookie,
        &token,
        &record_id,
        "not-a-version",
        serde_json::json!({ "action": "discard_all" }),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(problem["code"], "invalid_request");
}

#[tokio::test]
async fn a_decision_without_a_session_is_refused() {
    let (app, _) = harness().await;
    let record_id = "40000000-0000-4000-8000-000000000001";

    let response = app
        .clone()
        .oneshot(
            Request::post(format!(
                "/api/v1/admin/checkpoints/{record_id}/decisions"
            ))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                r#"{"expected_review_version":"review-2","selection":{"action":"discard_all"}}"#,
            ))
            .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_decision_without_the_write_token_is_refused() {
    let (app, _) = harness().await;
    let (cookie, _) = sign_in(&app).await;
    let record_id = "40000000-0000-4000-8000-000000000001";

    let response = app
        .clone()
        .oneshot(
            Request::post(format!(
                "/api/v1/admin/checkpoints/{record_id}/decisions"
            ))
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                r#"{"expected_review_version":"review-2","selection":{"action":"discard_all"}}"#,
            ))
            .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_range_that_ends_before_it_starts_is_refused() {
    let (app, _) = harness().await;
    let (cookie, _) = sign_in(&app).await;

    let (status, problem) = conflicts(&app, &cookie, "2026-12-07", "2026-12-06").await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(problem["code"], "invalid_request");
}

#[tokio::test]
async fn a_range_that_is_too_wide_is_refused() {
    let (app, _) = harness().await;
    let (cookie, _) = sign_in(&app).await;

    let (status, problem) = conflicts(&app, &cookie, "2020-01-01", "2026-12-06").await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(problem["code"], "invalid_request");
}

#[tokio::test]
async fn a_missing_range_is_refused() {
    let (app, _) = harness().await;
    let (cookie, _) = sign_in(&app).await;

    let response = app
        .clone()
        .oneshot(
            Request::get("/api/v1/admin/conflicts")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_later_revision_of_the_kept_candidate_reopens_the_review() {
    let (app, _) = harness().await;
    let (cookie, token) = sign_in(&app).await;
    let record_id = conflict(&app, &cookie, &token).await;

    let (_, view) = checkpoint(&app, &cookie, &record_id).await;
    let version = view["review_version"]
        .as_str()
        .expect("a version")
        .to_string();
    let candidate_id = view["candidates"][0]["candidate_id"]
        .as_str()
        .expect("a candidate")
        .to_string();
    let kept_reading = view["candidates"][0]["reading_id"]
        .as_str()
        .expect("a reading")
        .to_string();

    let (status, answer) = decide(
        &app,
        &cookie,
        &token,
        &record_id,
        &version,
        serde_json::json!({ "action": "keep_candidate", "candidate_id": candidate_id }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(answer["outcome"]["status"], "accepted");

    // The phone corrects the reading it sent, and the checkpoint waits for a new look.
    let upload_token = pair(&app, &cookie, &token, "Caregiver phone A").await;
    let (status, _) = upload(
        &app,
        &upload_token,
        vec![serde_json::json!({
            "reading_id": kept_reading,
            "revision": 2,
            "tracking_date": TRACKING_DATE,
            "checkpoint_id": "morning_quiet",
            "measurement": {
                "spo2_percent": 96.5,
                "heart_rate_bpm": 67,
                "measured_at": "2026-12-06T00:30:00Z",
                "entered_time_zone": "Asia/Shanghai",
                "entered_offset_minutes": 480
            }
        })],
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, view) = checkpoint(&app, &cookie, &record_id).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        view["outcome"]["status"], "needs_review",
        "the changed reading waits for a new decision"
    );
    assert_eq!(view["decisions"].as_array().expect("a list").len(), 1);
}

#[tokio::test]
async fn two_simultaneous_decisions_keep_one_of_them() {
    let directory = std::path::Path::new("target").join("review-race");
    std::fs::create_dir_all(&directory).expect("the test directory is created");
    let path = directory.join(format!("spo2-{}.sqlite3", uuid::Uuid::new_v4()));

    let store = Store::open(&path).await.expect("the database opens");
    let app = api_with(store).await;
    let (cookie, token) = sign_in(&app).await;
    let record_id = conflict(&app, &cookie, &token).await;

    let (_, view) = checkpoint(&app, &cookie, &record_id).await;
    let version = view["review_version"]
        .as_str()
        .expect("a version")
        .to_string();
    let selection = serde_json::json!({ "action": "discard_all" });

    let first = decide(
        &app,
        &cookie,
        &token,
        &record_id,
        &version,
        selection.clone(),
    );
    let second = decide(&app, &cookie, &token, &record_id, &version, selection);
    let (first, second) = tokio::join!(first, second);

    let statuses = [first.0, second.0];
    assert!(
        statuses.contains(&StatusCode::CREATED),
        "one decision is written: {statuses:?}"
    );
    assert!(
        statuses.contains(&StatusCode::CONFLICT),
        "the other one is refused: {statuses:?}"
    );
}

#[tokio::test]
async fn a_discard_survives_a_restart() {
    let directory = std::path::Path::new("target").join("review-restart");
    std::fs::create_dir_all(&directory).expect("the test directory is created");
    let path = directory.join(format!("spo2-{}.sqlite3", uuid::Uuid::new_v4()));

    let store = Store::open(&path).await.expect("the database opens");
    let app = api_with(store).await;
    let (cookie, token) = sign_in(&app).await;
    let record_id = conflict(&app, &cookie, &token).await;

    let (_, view) = checkpoint(&app, &cookie, &record_id).await;
    let version = view["review_version"]
        .as_str()
        .expect("a version")
        .to_string();

    let (status, _) = decide(
        &app,
        &cookie,
        &token,
        &record_id,
        &version,
        serde_json::json!({ "action": "discard_all" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    drop(app);

    let store = Store::open(&path).await.expect("the database opens again");
    let app = api_with(store).await;
    let (cookie, _) = sign_in(&app).await;

    let (status, view) = checkpoint(&app, &cookie, &record_id).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["outcome"]["status"], "discarded");
    assert_eq!(view["decisions"].as_array().expect("a list").len(), 1);
}

#[tokio::test]
async fn a_replacement_survives_a_restart() {
    let directory = std::path::Path::new("target").join("review-restart");
    std::fs::create_dir_all(&directory).expect("the test directory is created");
    let path = directory.join(format!("spo2-{}.sqlite3", uuid::Uuid::new_v4()));

    let store = Store::open(&path).await.expect("the database opens");
    let app = api_with(store).await;
    let (cookie, token) = sign_in(&app).await;
    let record_id = conflict(&app, &cookie, &token).await;

    let (_, view) = checkpoint(&app, &cookie, &record_id).await;
    let version = view["review_version"]
        .as_str()
        .expect("a version")
        .to_string();

    let (status, _) = decide(
        &app,
        &cookie,
        &token,
        &record_id,
        &version,
        serde_json::json!({
            "action": "enter_replacement",
            "measurement": {
                "spo2_percent": 98,
                "heart_rate_bpm": 86,
                "measured_at": "2026-12-06T00:32:00Z",
                "entered_time_zone": "Asia/Shanghai",
                "entered_offset_minutes": 480
            }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    drop(app);

    let store = Store::open(&path).await.expect("the database opens again");
    let app = api_with(store).await;
    let (cookie, _) = sign_in(&app).await;

    let (status, view) = checkpoint(&app, &cookie, &record_id).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["outcome"]["status"], "accepted");
    assert_eq!(view["outcome"]["source"], "manual");
    assert_eq!(view["decisions"].as_array().expect("a list").len(), 1);
}

#[tokio::test]
async fn the_upload_and_the_review_answer_with_the_same_state() {
    let (app, _) = harness().await;
    let (cookie, token) = sign_in(&app).await;
    let record_id = conflict(&app, &cookie, &token).await;

    let (_, view) = checkpoint(&app, &cookie, &record_id).await;
    let version = view["review_version"]
        .as_str()
        .expect("a version")
        .to_string();

    let (status, _) = decide(
        &app,
        &cookie,
        &token,
        &record_id,
        &version,
        serde_json::json!({ "action": "discard_all" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // The phone uploads again, and the answer agrees with the review of the checkpoint.
    let upload_token = pair(&app, &cookie, &token, "Caregiver phone A").await;
    let (status, answer) = upload(
        &app,
        &upload_token,
        vec![serde_json::json!({
            "reading_id": "30000000-0000-4000-8000-000000000009",
            "revision": 1,
            "tracking_date": TRACKING_DATE,
            "checkpoint_id": "morning_quiet",
            "measurement": {
                "spo2_percent": 97.5,
                "heart_rate_bpm": 67,
                "measured_at": "2026-12-06T00:30:00Z",
                "entered_time_zone": "Asia/Shanghai",
                "entered_offset_minutes": 480
            }
        })],
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let uploaded = answer["checkpoints"][0]["status"]
        .as_str()
        .expect("the state of the checkpoint")
        .to_string();

    let (status, view) = checkpoint(&app, &cookie, &record_id).await;
    assert_eq!(status, StatusCode::OK);
    let reviewed = view["outcome"]["status"]
        .as_str()
        .expect("the outcome of the checkpoint")
        .to_string();

    assert_eq!(
        uploaded, reviewed,
        "the upload and the review answer with the same state"
    );
}
