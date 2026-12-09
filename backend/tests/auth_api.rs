//! The operator routes: a session, the write token and the closed dashboard.

use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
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
    Clock, IdentityStore, SessionStore, StoredIdentity, StoredOperator, SystemClock,
};

const PASSWORD: &str = "correct horse battery";
const USERNAME: &str = "operator";

/// The versioned API with one operator and one identity.
async fn api_with_admin() -> Router {
    let store = Store::open_in_memory().await.expect("the migrations apply");
    let sessions = SqliteSessionStore::new(store.pool().clone());
    let identities = SqliteIdentityStore::new(store.pool().clone());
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

    Router::new().nest(
        "/api/v1",
        api_router(ApiState {
            sessions: Arc::new(sessions),
            identities: Arc::new(identities),
            devices: Arc::new(SqliteDeviceStore::new(store.pool().clone())),
            ingestion: Arc::new(SqliteIngestionStore::new(store.pool().clone())),
            review: Arc::new(SqliteReviewStore::new(store.pool().clone())),
            endpoint: "https://127.0.0.1:8443/api/v1".to_string(),
            server_key_sha256: "RBNvo1WzZ4oRRq0W9-hknpT7T8If536DEMBg9hyq_4o".to_string(),
            admin_enabled: true,
            clock: Arc::new(SystemClock),
        }),
    )
}

/// The versioned API without any operator credential.
async fn api_without_admin() -> Router {
    let store = Store::open_in_memory().await.expect("the migrations apply");
    Router::new().nest(
        "/api/v1",
        api_router(ApiState {
            sessions: Arc::new(SqliteSessionStore::new(store.pool().clone())),
            identities: Arc::new(SqliteIdentityStore::new(store.pool().clone())),
            devices: Arc::new(SqliteDeviceStore::new(store.pool().clone())),
            ingestion: Arc::new(SqliteIngestionStore::new(store.pool().clone())),
            review: Arc::new(SqliteReviewStore::new(store.pool().clone())),
            endpoint: "https://127.0.0.1:8443/api/v1".to_string(),
            server_key_sha256: "RBNvo1WzZ4oRRq0W9-hknpT7T8If536DEMBg9hyq_4o".to_string(),
            admin_enabled: false,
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

#[tokio::test]
async fn an_unauthenticated_client_cannot_read_health_data() {
    let app = api_with_admin().await;

    let response = app
        .oneshot(
            Request::get("/api/v1/admin/conflicts")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "application/problem+json"
    );
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    let problem = serde_json::from_slice::<serde_json::Value>(&body).unwrap();
    assert_eq!(problem["code"], "unauthorized");
}

#[tokio::test]
async fn an_unauthenticated_client_cannot_issue_pairing_codes() {
    let app = api_with_admin().await;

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
async fn a_wrong_password_is_refused() {
    let app = api_with_admin().await;

    let response = app
        .oneshot(
            Request::post("/api/v1/admin/sessions")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(format!(
                    r#"{{"username":"{USERNAME}","password":"wrong horse battery"}}"#
                )))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_signed_in_client_receives_a_session_and_a_write_token() {
    let app = api_with_admin().await;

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
        .to_string();
    assert!(cookie.starts_with("tracker_session="));
    assert!(cookie.contains("HttpOnly"));
    assert!(cookie.contains("SameSite=Strict"));
    assert!(cookie.contains("Secure"));

    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    let session = serde_json::from_slice::<serde_json::Value>(&body).unwrap();
    let token = session["csrf_token"].as_str().expect("a write token");
    assert!(!token.is_empty());
    assert!(
        !cookie.contains(token),
        "the write token is not the session"
    );
}

#[tokio::test]
async fn a_signed_in_client_reaches_the_operator_routes() {
    let app = api_with_admin().await;
    let (cookie, _) = sign_in(&app).await;

    let response = app
        .oneshot(
            Request::get("/api/v1/admin/conflicts")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_ne!(
        response.status(),
        StatusCode::UNAUTHORIZED,
        "the session opens the operator routes"
    );
}

#[tokio::test]
async fn a_write_without_the_write_token_is_refused() {
    let app = api_with_admin().await;
    let (cookie, _) = sign_in(&app).await;

    let response = app
        .oneshot(
            Request::post("/api/v1/admin/pairing-codes")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_write_with_the_wrong_write_token_is_refused() {
    let app = api_with_admin().await;
    let (cookie, _) = sign_in(&app).await;

    let response = app
        .oneshot(
            Request::post("/api/v1/admin/pairing-codes")
                .header(header::COOKIE, cookie)
                .header("x-csrf-token", "not-the-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_write_with_the_write_token_is_allowed() {
    let app = api_with_admin().await;
    let (cookie, token) = sign_in(&app).await;

    let response = app
        .oneshot(
            Request::post("/api/v1/admin/pairing-codes")
                .header(header::COOKIE, cookie)
                .header("x-csrf-token", token)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_ne!(response.status(), StatusCode::UNAUTHORIZED);
    assert_ne!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_unknown_session_is_refused() {
    let app = api_with_admin().await;

    let response = app
        .oneshot(
            Request::get("/api/v1/admin/conflicts")
                .header(header::COOKIE, "tracker_session=not-a-session")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn signing_out_ends_the_session() {
    let app = api_with_admin().await;
    let (cookie, token) = sign_in(&app).await;

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/api/v1/admin/session")
                .header(header::COOKIE, cookie.clone())
                .header("x-csrf-token", token)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let response = app
        .oneshot(
            Request::get("/api/v1/admin/conflicts")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_device_routes_do_not_need_a_session() {
    let app = api_with_admin().await;

    let response = app
        .oneshot(
            Request::get("/api/v1/instance")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    let instance = serde_json::from_slice::<serde_json::Value>(&body).unwrap();
    assert_eq!(instance["instance_id"], "instance-1");
}

#[tokio::test]
async fn a_dashboard_without_a_credential_stays_closed() {
    let app = api_without_admin().await;

    let response = app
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

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}
