//! Pairing a phone with the shared subject.

use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use axum::Router;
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

/// The versioned API with one operator, one identity and one subject.
async fn api() -> Router {
    api_with(Store::open_in_memory().await.expect("the migrations apply")).await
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

/// Issues a pairing code as the operator.
async fn issue_code(app: &Router, cookie: &str, token: &str) -> serde_json::Value {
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
    serde_json::from_slice(&body).expect("the body is a pairing payload")
}

/// Claims a code as a phone.
async fn claim(app: &Router, body: serde_json::Value) -> (StatusCode, serde_json::Value) {
    let response = app
        .clone()
        .oneshot(
            Request::post("/api/v1/pairing/claims")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    let value = serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
    (status, value)
}

#[tokio::test]
async fn the_dashboard_issues_a_pairing_code() {
    let app = api().await;
    let (cookie, token) = sign_in(&app).await;

    let payload = issue_code(&app, &cookie, &token).await;

    assert_eq!(payload["version"], 1);
    assert_eq!(payload["endpoint"], "https://192.168.1.42:8443/api/v1");
    assert_eq!(payload["server_key_sha256"], FINGERPRINT);
    let code = payload["pairing_code"].as_str().expect("a pairing code");
    assert!(code.len() >= 22, "the code is long enough: {code}");
    assert!(
        code.chars()
            .all(|character| character.is_ascii_alphanumeric()
                || character == '_'
                || character == '-'),
        "the code is opaque"
    );
    assert!(payload["expires_at"].as_str().is_some());
}

#[tokio::test]
async fn a_phone_claims_the_code() {
    let app = api().await;
    let (cookie, token) = sign_in(&app).await;
    let payload = issue_code(&app, &cookie, &token).await;
    let code = payload["pairing_code"]
        .as_str()
        .expect("a pairing code")
        .to_string();

    let (status, enrollment) = claim(
        &app,
        serde_json::json!({ "pairing_code": code, "device_label": "Caregiver phone A" }),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        enrollment["subject_id"],
        "10000000-0000-4000-8000-000000000001"
    );
    assert_eq!(enrollment["subject_time_zone"], "Asia/Shanghai");
    let device_id = enrollment["device_id"].as_str().expect("a device id");
    assert!(!device_id.is_empty());
    let upload_token = enrollment["upload_token"]
        .as_str()
        .expect("an upload token");
    assert!(upload_token.len() >= 32, "the token is long enough");
}

#[tokio::test]
async fn a_second_claim_of_the_same_code_fails() {
    let app = api().await;
    let (cookie, token) = sign_in(&app).await;
    let payload = issue_code(&app, &cookie, &token).await;
    let code = payload["pairing_code"]
        .as_str()
        .expect("a pairing code")
        .to_string();
    let body = serde_json::json!({ "pairing_code": code, "device_label": "Caregiver phone A" });

    let (status, _) = claim(&app, body.clone()).await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, problem) = claim(&app, body).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(problem["code"], "pairing_code_unavailable");
}

#[tokio::test]
async fn an_expired_code_cannot_be_claimed() {
    let store = Store::open_in_memory().await.expect("the migrations apply");
    let devices = SqliteDeviceStore::new(store.pool().clone());
    let now = SystemClock.now();
    let secret = "an_expired_pairing_code_of_the_right_length";

    devices
        .save_pairing_code(
            spo2_tracker_backend::application::ports::StoredPairingCode {
                id: "code-1".to_string(),
                code_hash: auth::hash_token(secret),
                created_at: now,
                expires_at: now - chrono::Duration::seconds(1),
                claimed_at: None,
                claimed_device_id: None,
            },
        )
        .await
        .expect("the code is stored");

    let app = api_with(store).await;
    let (status, problem) = claim(
        &app,
        serde_json::json!({ "pairing_code": secret, "device_label": "Caregiver phone A" }),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(problem["code"], "pairing_code_unavailable");
}

#[tokio::test]
async fn a_phone_that_pairs_again_keeps_its_device() {
    let app = api().await;
    let (cookie, token) = sign_in(&app).await;
    let payload = issue_code(&app, &cookie, &token).await;
    let code = payload["pairing_code"]
        .as_str()
        .expect("a pairing code")
        .to_string();

    let (_, enrollment) = claim(
        &app,
        serde_json::json!({ "pairing_code": code, "device_label": "Caregiver phone A" }),
    )
    .await;
    let device_id = enrollment["device_id"]
        .as_str()
        .expect("a device id")
        .to_string();
    let first_token = enrollment["upload_token"]
        .as_str()
        .expect("an upload token")
        .to_string();

    // The operator issues a fresh code after the address of the backend changed.
    let payload = issue_code(&app, &cookie, &token).await;
    let code = payload["pairing_code"]
        .as_str()
        .expect("a pairing code")
        .to_string();

    let (status, enrollment) = claim(
        &app,
        serde_json::json!({
            "pairing_code": code,
            "device_label": "Caregiver phone A",
            "device_id": device_id,
        }),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        enrollment["device_id"].as_str(),
        Some(device_id.as_str()),
        "the phone keeps its device"
    );
    let second_token = enrollment["upload_token"]
        .as_str()
        .expect("an upload token");
    assert_ne!(second_token, first_token, "the credential is fresh");
}

#[tokio::test]
async fn a_revoked_device_may_not_come_back() {
    let app = api().await;
    let (cookie, token) = sign_in(&app).await;
    let payload = issue_code(&app, &cookie, &token).await;
    let code = payload["pairing_code"]
        .as_str()
        .expect("a pairing code")
        .to_string();
    let (_, enrollment) = claim(
        &app,
        serde_json::json!({ "pairing_code": code, "device_label": "Caregiver phone A" }),
    )
    .await;
    let device_id = enrollment["device_id"]
        .as_str()
        .expect("a device id")
        .to_string();

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/admin/devices/{device_id}"))
                .header(header::COOKIE, cookie.clone())
                .header("x-csrf-token", token.clone())
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let payload = issue_code(&app, &cookie, &token).await;
    let code = payload["pairing_code"]
        .as_str()
        .expect("a pairing code")
        .to_string();
    let (status, problem) = claim(
        &app,
        serde_json::json!({
            "pairing_code": code,
            "device_label": "Caregiver phone A",
            "device_id": device_id,
        }),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(problem["code"], "invalid_request");
}

#[tokio::test]
async fn revoking_an_unknown_device_answers_not_found() {
    let app = api().await;
    let (cookie, token) = sign_in(&app).await;

    let response = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/v1/admin/devices/30000000-0000-4000-8000-000000000009")
                .header(header::COOKIE, cookie)
                .header("x-csrf-token", token)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_unauthenticated_client_cannot_issue_a_pairing_code() {
    let app = api().await;

    let response = app
        .oneshot(
            Request::post("/api/v1/admin/pairing-codes")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_malformed_claim_is_refused() {
    let app = api().await;

    let (status, problem) = claim(
        &app,
        serde_json::json!({ "pairing_code": "short", "device_label": "Caregiver phone A" }),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(problem["code"], "invalid_request");
}
