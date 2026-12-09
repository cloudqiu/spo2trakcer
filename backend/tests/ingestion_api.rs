//! Uploading reading revisions from a paired phone.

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
const READING: &str = "30000000-0000-4000-8000-000000000001";
const OTHER_READING: &str = "30000000-0000-4000-8000-000000000002";
const THIRD_READING: &str = "30000000-0000-4000-8000-000000000003";
const MORNING: &str = "2026-12-06";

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

/// Pairs a phone and returns its device id and its upload credential.
async fn pair(app: &Router, label: &str) -> (String, String) {
    let (cookie, token) = sign_in(app).await;
    let response = app
        .clone()
        .oneshot(
            Request::post("/api/v1/admin/pairing-codes")
                .header(header::COOKIE, cookie)
                .header("x-csrf-token", token)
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

    (
        enrollment["device_id"]
            .as_str()
            .expect("a device id")
            .to_string(),
        enrollment["upload_token"]
            .as_str()
            .expect("an upload token")
            .to_string(),
    )
}

/// One reading revision of a batch.
fn revision(
    reading_id: &str,
    number: u32,
    checkpoint: &str,
    spo2: f64,
    beats: i64,
    measured_at: &str,
) -> serde_json::Value {
    serde_json::json!({
        "reading_id": reading_id,
        "revision": number,
        "tracking_date": MORNING,
        "checkpoint_id": checkpoint,
        "measurement": {
            "spo2_percent": spo2,
            "heart_rate_bpm": beats,
            "measured_at": measured_at,
            "entered_time_zone": "Asia/Shanghai",
            "entered_offset_minutes": 480
        }
    })
}

/// A batch with one reading revision.
fn batch(revision: serde_json::Value) -> serde_json::Value {
    serde_json::json!({ "readings": [revision] })
}

/// Uploads a batch with the credential of a phone.
async fn upload(
    app: &Router,
    token: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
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

/// Reads the review version of the checkpoint.
async fn review_version(pool: &SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT review_version FROM checkpoints LIMIT 1")
        .fetch_one(pool)
        .await
        .expect("the checkpoint can be read")
}

/// Counts the rows of a table.
async fn count(pool: &SqlitePool, table: &str) -> i64 {
    let query = format!("SELECT COUNT(*) FROM {table}");
    sqlx::query_scalar::<_, i64>(&query)
        .fetch_one(pool)
        .await
        .expect("the table can be counted")
}

#[tokio::test]
async fn a_batch_is_stored_and_answered_with_a_receipt() {
    let (app, pool) = harness().await;
    let (_, token) = pair(&app, "Caregiver phone A").await;

    let (status, answer) = upload(
        &app,
        &token,
        batch(revision(
            READING,
            1,
            "morning_quiet",
            97.5,
            67,
            "2026-12-06T00:30:00Z",
        )),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(answer["receipts"][0]["status"], "stored");
    assert_eq!(answer["receipts"][0]["revision"], 1);
    assert_eq!(answer["checkpoints"][0]["status"], "accepted");
    assert_eq!(answer["checkpoints"][0]["checkpoint_id"], "morning_quiet");
    assert_eq!(answer["checkpoints"][0]["tracking_date"], MORNING);

    assert_eq!(count(&pool, "readings").await, 1);
    assert_eq!(count(&pool, "reading_revisions").await, 1);
    assert_eq!(count(&pool, "checkpoints").await, 1);
}

#[tokio::test]
async fn an_exact_retry_is_acknowledged_without_a_duplicate() {
    let (app, pool) = harness().await;
    let (_, token) = pair(&app, "Caregiver phone A").await;
    let body = batch(revision(
        READING,
        1,
        "morning_quiet",
        97.5,
        67,
        "2026-12-06T00:30:00Z",
    ));

    let (status, _) = upload(&app, &token, body.clone()).await;
    assert_eq!(status, StatusCode::OK);

    let (status, answer) = upload(&app, &token, body).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(answer["receipts"][0]["status"], "duplicate");
    assert_eq!(count(&pool, "readings").await, 1);
    assert_eq!(count(&pool, "reading_revisions").await, 1);
}

#[tokio::test]
async fn a_retry_keeps_the_precision_of_the_measurement() {
    let (app, pool) = harness().await;
    let (_, token) = pair(&app, "Caregiver phone A").await;
    let body = batch(revision(
        READING,
        1,
        "morning_quiet",
        97.5,
        67,
        "2026-12-06T00:30:00.123456Z",
    ));

    let (status, _) = upload(&app, &token, body.clone()).await;
    assert_eq!(status, StatusCode::OK);

    let (status, answer) = upload(&app, &token, body).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        answer["receipts"][0]["status"], "duplicate",
        "the same instant is the same reading"
    );
    assert_eq!(count(&pool, "reading_revisions").await, 1);
}

#[tokio::test]
async fn the_same_revision_key_with_other_values_is_refused() {
    let (app, pool) = harness().await;
    let (_, token) = pair(&app, "Caregiver phone A").await;

    let (status, _) = upload(
        &app,
        &token,
        batch(revision(
            READING,
            1,
            "morning_quiet",
            97.5,
            67,
            "2026-12-06T00:30:00Z",
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, answer) = upload(
        &app,
        &token,
        batch(revision(
            READING,
            1,
            "morning_quiet",
            96.5,
            67,
            "2026-12-06T00:30:00Z",
        )),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(answer["receipts"][0]["status"], "rejected");
    assert_eq!(
        answer["receipts"][0]["error"]["code"],
        "revision_payload_mismatch"
    );
    assert_eq!(count(&pool, "reading_revisions").await, 1);
}

#[tokio::test]
async fn an_older_revision_does_not_replace_a_newer_one() {
    let (app, pool) = harness().await;
    let (_, token) = pair(&app, "Caregiver phone A").await;

    let (status, _) = upload(
        &app,
        &token,
        batch(revision(
            READING,
            2,
            "morning_quiet",
            97.5,
            67,
            "2026-12-06T00:30:00Z",
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, answer) = upload(
        &app,
        &token,
        batch(revision(
            READING,
            1,
            "morning_quiet",
            96.5,
            67,
            "2026-12-06T00:30:00Z",
        )),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(answer["receipts"][0]["status"], "superseded");

    let newest: i64 =
        sqlx::query_scalar("SELECT MAX(revision) FROM reading_revisions WHERE reading_id = ?")
            .bind(READING)
            .fetch_one(&pool)
            .await
            .expect("the revisions can be read");
    assert_eq!(newest, 2, "the newer revision stays the active one");
    assert_eq!(
        count(&pool, "reading_revisions").await,
        2,
        "the history is kept"
    );
}

#[tokio::test]
async fn a_reading_keeps_its_checkpoint() {
    let (app, pool) = harness().await;
    let (_, token) = pair(&app, "Caregiver phone A").await;

    let (status, _) = upload(
        &app,
        &token,
        batch(revision(
            READING,
            1,
            "morning_quiet",
            97.5,
            67,
            "2026-12-06T00:30:00Z",
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, answer) = upload(
        &app,
        &token,
        batch(revision(
            READING,
            2,
            "lunchtime",
            97.5,
            67,
            "2026-12-06T04:00:00Z",
        )),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(answer["receipts"][0]["status"], "rejected");
    assert_eq!(
        answer["receipts"][0]["error"]["code"],
        "reading_checkpoint_mismatch"
    );
    assert_eq!(count(&pool, "reading_revisions").await, 1);
}

#[tokio::test]
async fn a_conflicting_candidate_moves_the_checkpoint_into_review() {
    let (app, pool) = harness().await;
    let (_, first) = pair(&app, "Caregiver phone A").await;
    let (_, second) = pair(&app, "Caregiver phone B").await;

    let (status, answer) = upload(
        &app,
        &first,
        batch(revision(
            READING,
            1,
            "morning_quiet",
            97.5,
            67,
            "2026-12-06T00:30:00Z",
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(answer["checkpoints"][0]["status"], "accepted");

    let (status, answer) = upload(
        &app,
        &second,
        batch(revision(
            OTHER_READING,
            1,
            "morning_quiet",
            96.5,
            67,
            "2026-12-06T00:30:00Z",
        )),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(answer["receipts"][0]["status"], "stored");
    assert_eq!(
        answer["checkpoints"][0]["status"], "needs_review",
        "the conflicting candidate moves the checkpoint into review"
    );

    assert_eq!(
        count(&pool, "readings").await,
        2,
        "both submissions are kept"
    );
    assert_eq!(count(&pool, "reading_revisions").await, 2);
    assert_eq!(
        count(&pool, "checkpoints").await,
        1,
        "both share the checkpoint"
    );
}

#[tokio::test]
async fn candidates_that_agree_share_the_outcome() {
    let (app, pool) = harness().await;
    let (_, first) = pair(&app, "Caregiver phone A").await;
    let (_, second) = pair(&app, "Caregiver phone B").await;

    let (status, _) = upload(
        &app,
        &first,
        batch(revision(
            READING,
            1,
            "morning_quiet",
            97.5,
            67,
            "2026-12-06T00:30:00Z",
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, answer) = upload(
        &app,
        &second,
        batch(revision(
            OTHER_READING,
            1,
            "morning_quiet",
            97.5,
            67,
            "2026-12-06T00:30:00Z",
        )),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        answer["checkpoints"][0]["status"], "accepted",
        "equal values share the outcome"
    );
    assert_eq!(count(&pool, "readings").await, 2, "both sources are kept");
}

#[tokio::test]
async fn a_phone_without_a_credential_cannot_upload() {
    let (app, _) = harness().await;

    let response = app
        .clone()
        .oneshot(
            Request::post("/api/v1/reading-batches")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    batch(revision(
                        READING,
                        1,
                        "morning_quiet",
                        97.5,
                        67,
                        "2026-12-06T00:30:00Z",
                    ))
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn an_unknown_credential_cannot_upload() {
    let (app, _) = harness().await;

    let (status, problem) = upload(
        &app,
        "a-token-that-belongsto-no-device",
        batch(revision(
            READING,
            1,
            "morning_quiet",
            97.5,
            67,
            "2026-12-06T00:30:00Z",
        )),
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(problem["code"], "unauthorized");
}

#[tokio::test]
async fn a_revoked_device_cannot_upload() {
    let (app, _) = harness().await;
    let (device_id, token) = pair(&app, "Caregiver phone A").await;
    let (cookie, write_token) = sign_in(&app).await;

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/admin/devices/{device_id}"))
                .header(header::COOKIE, cookie)
                .header("x-csrf-token", write_token)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let (status, problem) = upload(
        &app,
        &token,
        batch(revision(
            READING,
            1,
            "morning_quiet",
            97.5,
            67,
            "2026-12-06T00:30:00Z",
        )),
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(problem["code"], "unauthorized");
}

#[tokio::test]
async fn an_empty_batch_is_refused() {
    let (app, pool) = harness().await;
    let (_, token) = pair(&app, "Caregiver phone A").await;

    let (status, problem) = upload(&app, &token, serde_json::json!({ "readings": [] })).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(problem["code"], "invalid_request");
    assert_eq!(count(&pool, "reading_revisions").await, 0);
}

#[tokio::test]
async fn a_batch_that_is_too_large_is_refused() {
    let (app, pool) = harness().await;
    let (_, token) = pair(&app, "Caregiver phone A").await;

    let readings: Vec<serde_json::Value> = (0..101)
        .map(|number| {
            revision(
                &format!("30000000-0000-4000-8000-{number:012}"),
                1,
                "morning_quiet",
                97.5,
                67,
                "2026-12-06T00:30:00Z",
            )
        })
        .collect();
    let (status, problem) = upload(&app, &token, serde_json::json!({ "readings": readings })).await;

    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(problem["code"], "batch_too_large");
    assert_eq!(count(&pool, "reading_revisions").await, 0);
}

#[tokio::test]
async fn a_batch_with_a_repeated_revision_key_is_refused() {
    let (app, pool) = harness().await;
    let (_, token) = pair(&app, "Caregiver phone A").await;

    let one = revision(
        READING,
        1,
        "morning_quiet",
        97.5,
        67,
        "2026-12-06T00:30:00Z",
    );
    let (status, problem) = upload(
        &app,
        &token,
        serde_json::json!({ "readings": [one.clone(), one] }),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(problem["code"], "invalid_request");
    assert_eq!(count(&pool, "reading_revisions").await, 0);
}

#[tokio::test]
async fn a_revision_number_of_zero_is_refused() {
    let (app, _) = harness().await;
    let (_, token) = pair(&app, "Caregiver phone A").await;

    let (status, problem) = upload(
        &app,
        &token,
        batch(revision(
            READING,
            0,
            "morning_quiet",
            97.5,
            67,
            "2026-12-06T00:30:00Z",
        )),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(problem["code"], "invalid_request");
}

#[tokio::test]
async fn an_unusable_measurement_is_refused_on_its_own() {
    let (app, pool) = harness().await;
    let (_, token) = pair(&app, "Caregiver phone A").await;

    let mut broken = revision(
        READING,
        1,
        "morning_quiet",
        97.5,
        67,
        "2026-12-06T00:30:00Z",
    );
    broken["measurement"]["entered_time_zone"] = serde_json::json!("Middle/Earth");

    let (status, answer) = upload(
        &app,
        &token,
        serde_json::json!({
            "readings": [
                broken,
                revision(
                    OTHER_READING,
                    1,
                    "lunchtime",
                    97.5,
                    67,
                    "2026-12-06T04:00:00Z"
                )
            ]
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(answer["receipts"][0]["status"], "rejected");
    assert_eq!(
        answer["receipts"][0]["error"]["code"],
        "invalid_measurement"
    );
    assert_eq!(
        answer["receipts"][1]["status"], "stored",
        "the rest of the batch still lands"
    );
    assert_eq!(count(&pool, "reading_revisions").await, 1);
}

#[tokio::test]
async fn a_malformed_body_is_refused() {
    let (app, _) = harness().await;
    let (_, token) = pair(&app, "Caregiver phone A").await;

    let response = app
        .clone()
        .oneshot(
            Request::post("/api/v1/reading-batches")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::from("not json"))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_candidate_that_advances_moves_the_review_version() {
    let (app, pool) = harness().await;
    let (_, token) = pair(&app, "Caregiver phone A").await;

    let (status, _) = upload(
        &app,
        &token,
        batch(revision(
            READING,
            1,
            "morning_quiet",
            97.5,
            67,
            "2026-12-06T00:30:00Z",
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        review_version(&pool).await,
        2,
        "the first candidate moves the version of the checkpoint"
    );

    let (status, _) = upload(
        &app,
        &token,
        serde_json::json!({
            "readings": [
                revision(
                    OTHER_READING,
                    1,
                    "morning_quiet",
                    96.5,
                    67,
                    "2026-12-06T00:30:00Z",
                ),
                revision(
                    THIRD_READING,
                    1,
                    "morning_quiet",
                    95.5,
                    67,
                    "2026-12-06T00:30:00Z",
                )
            ]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        review_version(&pool).await,
        4,
        "every candidate that advances moves the version of the checkpoint"
    );
}

#[tokio::test]
async fn parallel_retries_are_acknowledged_without_a_duplicate() {
    // The database lives under the build directory, so a locked file cannot pile up in
    // the temporary directory of the machine.
    let directory = std::path::Path::new("target").join("parallel-ingestion");
    std::fs::create_dir_all(&directory).expect("the test directory is created");
    let path = directory.join(format!("spo2-{}.sqlite3", uuid::Uuid::new_v4()));
    let store = Store::open(&path).await.expect("the database opens");
    let pool = store.pool().clone();
    let app = api_with(store).await;
    let (_, token) = pair(&app, "Caregiver phone A").await;
    let body = batch(revision(
        READING,
        1,
        "morning_quiet",
        97.5,
        67,
        "2026-12-06T00:30:00Z",
    ));

    let first = upload(&app, &token, body.clone());
    let second = upload(&app, &token, body);
    let (first, second) = tokio::join!(first, second);

    assert_eq!(first.0, StatusCode::OK);
    assert_eq!(second.0, StatusCode::OK);
    assert_eq!(
        count(&pool, "reading_revisions").await,
        1,
        "a parallel retry writes nothing twice"
    );

    drop(app);
    drop(pool);
}
