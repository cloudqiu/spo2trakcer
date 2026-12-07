use std::future::Future;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

use spo2_tracker_backend::adapters::http::router;
use spo2_tracker_backend::application::ports::{Readiness, ReadinessProbe};

#[derive(Clone)]
struct Ready;

impl ReadinessProbe for Ready {
    fn probe(&self) -> impl Future<Output = Readiness> + Send + 'static {
        std::future::ready(Readiness::Ready)
    }
}

#[derive(Clone)]
struct NotReady;

impl ReadinessProbe for NotReady {
    fn probe(&self) -> impl Future<Output = Readiness> + Send + 'static {
        std::future::ready(Readiness::NotReady {
            reason: "storage is unreachable".to_string(),
        })
    }
}

#[tokio::test]
async fn health_reports_the_running_service() {
    let response = router(Ready)
        .oneshot(Request::get("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    assert_eq!(body.as_ref(), br#"{"status":"ok"}"#);
}

#[tokio::test]
async fn readiness_succeeds_when_every_dependency_is_available() {
    let response = router(Ready)
        .oneshot(Request::get("/ready").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    assert_eq!(body.as_ref(), br#"{"status":"ready","reason":null}"#);
}

#[tokio::test]
async fn readiness_fails_when_a_dependency_is_missing() {
    let response = router(NotReady)
        .oneshot(Request::get("/ready").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    assert_eq!(
        body.as_ref(),
        br#"{"status":"not_ready","reason":"storage is unreachable"}"#
    );
}
