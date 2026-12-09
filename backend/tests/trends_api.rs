//! The trends of the checkpoints.
//!
//! The tests seed the store the way the phones do and then look at the page of the
//! dashboard: the values of the graphs, the gaps and the table beside them.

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
const ZONE: &str = "Asia/Shanghai";
const FIRST_READING: &str = "30000000-0000-4000-8000-000000000001";
const SECOND_READING: &str = "30000000-0000-4000-8000-000000000002";
const THIRD_READING: &str = "30000000-0000-4000-8000-000000000003";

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
            tracking_time_zone: ZONE.to_string(),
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
fn revision(
    reading_id: &str,
    tracking_date: &str,
    checkpoint_id: &str,
    spo2: f64,
    beats: i64,
) -> serde_json::Value {
    serde_json::json!({
        "reading_id": reading_id,
        "revision": 1,
        "tracking_date": tracking_date,
        "checkpoint_id": checkpoint_id,
        "measurement": {
            "spo2_percent": spo2,
            "heart_rate_bpm": beats,
            "measured_at": format!("{tracking_date}T00:30:00Z"),
            "entered_time_zone": ZONE,
            "entered_offset_minutes": 480
        }
    })
}

/// Uploads a batch with the credential of a phone.
async fn upload(app: &Router, token: &str, readings: Vec<serde_json::Value>) -> StatusCode {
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
    assert_eq!(status, StatusCode::OK);
    status
}

/// Loads the state of a checkpoint.
async fn checkpoint(app: &Router, cookie: &str, record_id: &str) -> serde_json::Value {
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
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 16384).await.unwrap();
    serde_json::from_slice(&body).expect("the state of the checkpoint")
}

/// The record of the checkpoint of a day.
async fn record_of(app: &Router, cookie: &str, tracking_date: &str) -> String {
    let response = app
        .clone()
        .oneshot(
            Request::get(format!(
                "/api/v1/admin/conflicts?from={tracking_date}&through={tracking_date}"
            ))
            .header(header::COOKIE, cookie.to_string())
            .body(Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();
    let body = to_bytes(response.into_body(), 8192).await.unwrap();
    let list = serde_json::from_slice::<serde_json::Value>(&body).unwrap();
    list["conflicts"][0]["checkpoint_record_id"]
        .as_str()
        .expect("a checkpoint record")
        .to_string()
}

/// Records a decision.
async fn decide(
    app: &Router,
    cookie: &str,
    token: &str,
    record_id: &str,
    selection: serde_json::Value,
) -> serde_json::Value {
    let view = checkpoint(app, cookie, record_id).await;
    let version = view["review_version"].as_str().expect("a version");
    let body = serde_json::json!({
        "expected_review_version": version,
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
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = to_bytes(response.into_body(), 16384).await.unwrap();
    serde_json::from_slice(&body).expect("the state of the checkpoint")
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
    let body = to_bytes(response.into_body(), 262144).await.unwrap();
    (
        status,
        String::from_utf8(body.to_vec()).expect("the page is text"),
    )
}

/// Loads the trend series of the versioned API.
async fn api_trends(app: &Router, cookie: &str, query: &str) -> (StatusCode, serde_json::Value) {
    let response = app
        .clone()
        .oneshot(
            Request::get(format!(
                "/api/v1/admin/trends{}",
                query.trim_start_matches('/')
            ))
            .header(header::COOKIE, cookie.to_string())
            .body(Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let body = to_bytes(response.into_body(), 65536).await.unwrap();
    let value = serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
    (status, value)
}

/// The data of the graphs, as the page carries it.
fn chart_data(html: &str) -> serde_json::Value {
    let marker = r#"<script type="application/json" id="trend-data">"#;
    let start = html
        .find(marker)
        .expect("the page carries the data of the graphs")
        + marker.len();
    let end = start
        + html[start..]
            .find("</script>")
            .expect("the data of the graphs ends");
    serde_json::from_str(&html[start..end]).expect("the data of the graphs is JSON")
}

/// The values of one series of the graphs.
fn values(series: &serde_json::Value, key: &str) -> Vec<Option<f64>> {
    series[key]
        .as_array()
        .expect("a list of values")
        .iter()
        .map(|value| value.as_f64())
        .collect()
}

#[tokio::test]
async fn the_trends_show_the_accepted_reading_with_its_exact_values() {
    let (app, _) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let phone = pair(&app, &api_cookie, &api_token, "Caregiver phone A").await;
    let status = upload(
        &app,
        &phone,
        vec![revision(
            FIRST_READING,
            "2026-12-07",
            "morning_quiet",
            97.5,
            67,
        )],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(
        &app,
        &cookie,
        "/dashboard/trends?from=2026-12-07&through=2026-12-07",
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("97.5 %"), "the saturation is shown");
    assert!(body.contains("67 bpm"), "the heart rate is shown");
    assert!(
        body.contains("2026-12-07 08:30:00 (Asia/Shanghai)"),
        "the moment of the reading is shown"
    );
    assert!(
        body.contains("A reading of a phone"),
        "the source of the reading is shown"
    );

    let data = chart_data(&body);
    let series = &data["series"][0];
    assert_eq!(values(series, "spo2"), vec![Some(97.5)]);
    assert_eq!(values(series, "heartRate"), vec![Some(67.0)]);
    assert_eq!(
        series["unresolved"].as_array().expect("a list").len(),
        0,
        "nothing waits for a decision"
    );
}

#[tokio::test]
async fn the_trends_mark_a_checkpoint_that_waits_for_a_decision() {
    let (app, _) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let first = pair(&app, &api_cookie, &api_token, "Caregiver phone A").await;
    let second = pair(&app, &api_cookie, &api_token, "Caregiver phone B").await;
    upload(
        &app,
        &first,
        vec![revision(
            FIRST_READING,
            "2026-12-07",
            "morning_quiet",
            97.5,
            67,
        )],
    )
    .await;
    upload(
        &app,
        &second,
        vec![revision(
            SECOND_READING,
            "2026-12-07",
            "morning_quiet",
            96.5,
            67,
        )],
    )
    .await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(
        &app,
        &cookie,
        "/dashboard/trends?from=2026-12-07&through=2026-12-07",
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("Waiting for a decision"),
        "the table names the state of the checkpoint"
    );

    let data = chart_data(&body);
    let series = &data["series"][0];
    assert_eq!(
        values(series, "spo2"),
        vec![None],
        "a checkpoint that waits for a decision has no value"
    );
    assert_eq!(
        series["unresolved"].as_array().expect("a list"),
        &vec![serde_json::json!(0)],
        "the day is marked as waiting for a decision"
    );
}

#[tokio::test]
async fn a_discarded_checkpoint_is_left_out_of_the_graph_and_stays_in_the_table() {
    let (app, _) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let first = pair(&app, &api_cookie, &api_token, "Caregiver phone A").await;
    let second = pair(&app, &api_cookie, &api_token, "Caregiver phone B").await;
    upload(
        &app,
        &first,
        vec![revision(
            FIRST_READING,
            "2026-12-07",
            "morning_quiet",
            97.5,
            67,
        )],
    )
    .await;
    upload(
        &app,
        &second,
        vec![revision(
            SECOND_READING,
            "2026-12-07",
            "morning_quiet",
            96.5,
            67,
        )],
    )
    .await;
    let record_id = record_of(&app, &api_cookie, "2026-12-07").await;
    decide(
        &app,
        &api_cookie,
        &api_token,
        &record_id,
        serde_json::json!({ "action": "discard_all" }),
    )
    .await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(
        &app,
        &cookie,
        "/dashboard/trends?from=2026-12-07&through=2026-12-07",
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Discarded"), "the table names the state");

    let data = chart_data(&body);
    let series = &data["series"][0];
    assert_eq!(
        values(series, "spo2"),
        vec![None],
        "a discarded checkpoint has no point in the graph"
    );
    assert_eq!(
        series["unresolved"].as_array().expect("a list").len(),
        0,
        "a discarded checkpoint is not marked as waiting for a decision"
    );
}

#[tokio::test]
async fn a_manual_replacement_appears_in_the_trends() {
    let (app, _) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let first = pair(&app, &api_cookie, &api_token, "Caregiver phone A").await;
    let second = pair(&app, &api_cookie, &api_token, "Caregiver phone B").await;
    upload(
        &app,
        &first,
        vec![revision(
            FIRST_READING,
            "2026-12-07",
            "morning_quiet",
            97.5,
            67,
        )],
    )
    .await;
    upload(
        &app,
        &second,
        vec![revision(
            SECOND_READING,
            "2026-12-07",
            "morning_quiet",
            96.5,
            67,
        )],
    )
    .await;
    let record_id = record_of(&app, &api_cookie, "2026-12-07").await;
    decide(
        &app,
        &api_cookie,
        &api_token,
        &record_id,
        serde_json::json!({
            "action": "enter_replacement",
            "measurement": {
                "spo2_percent": 98,
                "heart_rate_bpm": 86,
                "measured_at": "2026-12-07T00:32:00Z",
                "entered_time_zone": ZONE,
                "entered_offset_minutes": 480
            }
        }),
    )
    .await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(
        &app,
        &cookie,
        "/dashboard/trends?from=2026-12-07&through=2026-12-07",
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("Entered by the operator"),
        "the table names the source of the reading"
    );

    let data = chart_data(&body);
    let series = &data["series"][0];
    assert_eq!(values(series, "spo2"), vec![Some(98.0)]);
    assert_eq!(values(series, "heartRate"), vec![Some(86.0)]);
}

#[tokio::test]
async fn the_trends_cover_every_day_of_the_range() {
    let (app, _) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let phone = pair(&app, &api_cookie, &api_token, "Caregiver phone A").await;
    upload(
        &app,
        &phone,
        vec![revision(
            FIRST_READING,
            "2026-12-07",
            "morning_quiet",
            97.5,
            67,
        )],
    )
    .await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(
        &app,
        &cookie,
        "/dashboard/trends?from=2026-12-06&through=2026-12-09",
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("No reading"),
        "a day without a reading is in the table"
    );

    let data = chart_data(&body);
    assert_eq!(
        data["dates"].as_array().expect("a list").len(),
        4,
        "every day of the range is on the axis"
    );
    let series = &data["series"][0];
    assert_eq!(
        values(series, "spo2"),
        vec![None, Some(97.5), None, None],
        "only the day with a reading has a value"
    );
}

#[tokio::test]
async fn the_filter_narrows_the_trends_to_one_checkpoint() {
    let (app, _) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let phone = pair(&app, &api_cookie, &api_token, "Caregiver phone A").await;
    upload(
        &app,
        &phone,
        vec![revision(
            FIRST_READING,
            "2026-12-07",
            "morning_quiet",
            97.5,
            67,
        )],
    )
    .await;
    upload(
        &app,
        &phone,
        vec![revision(THIRD_READING, "2026-12-07", "lunchtime", 96.0, 70)],
    )
    .await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(
        &app,
        &cookie,
        "/dashboard/trends?from=2026-12-07&through=2026-12-07",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let data = chart_data(&body);
    assert_eq!(
        data["series"].as_array().expect("a list").len(),
        4,
        "every checkpoint is shown by default"
    );

    let (status, body) = page(
        &app,
        &cookie,
        "/dashboard/trends?from=2026-12-07&through=2026-12-07&checkpoint=lunchtime",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let data = chart_data(&body);
    let series = data["series"].as_array().expect("a list");
    assert_eq!(series.len(), 1, "only the chosen checkpoint is shown");
    assert_eq!(series[0]["label"], "Lunchtime");
    assert_eq!(values(&series[0], "spo2"), vec![Some(96.0)]);
}

#[tokio::test]
async fn the_graphs_work_without_an_internet_connection() {
    let (app, _) = harness().await;
    let cookie = dashboard_sign_in(&app).await;

    let (status, body) = page(&app, &cookie, "/dashboard/trends").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("/dashboard/chart.umd.js"),
        "the chart library comes from the backend"
    );
    assert!(
        !body.contains("https://cdn"),
        "the page asks for no chart library from the internet"
    );
    assert!(
        !body.contains("http://cdn"),
        "the page asks for no chart library from the internet"
    );

    let response = app
        .clone()
        .oneshot(
            Request::get("/dashboard/chart.umd.js")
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
    let body = to_bytes(response.into_body(), 262144).await.unwrap();
    assert!(
        String::from_utf8_lossy(&body).contains("Chart.js"),
        "the bundle is the chart library"
    );
}

#[tokio::test]
async fn the_trends_page_needs_the_session_of_the_operator() {
    let (app, _) = harness().await;

    let response = app
        .clone()
        .oneshot(
            Request::get("/dashboard/trends")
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
async fn the_trend_route_answers_with_the_outcome_of_every_day() {
    let (app, _) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let phone = pair(&app, &api_cookie, &api_token, "Caregiver phone A").await;
    upload(
        &app,
        &phone,
        vec![revision(
            FIRST_READING,
            "2026-12-07",
            "morning_quiet",
            97.5,
            67,
        )],
    )
    .await;

    let (status, body) = api_trends(
        &app,
        &api_cookie,
        "/?from=2026-12-06&through=2026-12-08&checkpoint_id=morning_quiet",
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["checkpoint_id"], "morning_quiet");

    let days = body["days"].as_array().expect("a list of days");
    assert_eq!(days.len(), 3, "every day of the range is answered");
    assert_eq!(days[0]["tracking_date"], "2026-12-06");
    assert_eq!(days[0]["outcome"]["status"], "missing");
    assert!(
        days[0]["outcome"].get("measurement").is_none(),
        "a day without a reading carries no measurement"
    );
    assert!(
        days[0]["outcome"].get("source").is_none(),
        "a day without a reading carries no source"
    );

    assert_eq!(days[1]["tracking_date"], "2026-12-07");
    assert_eq!(days[1]["outcome"]["status"], "accepted");
    assert_eq!(days[1]["outcome"]["source"], "device");
    assert_eq!(
        days[1]["outcome"]["measurement"]["spo2_percent"].as_f64(),
        Some(97.5)
    );
    assert_eq!(
        days[1]["outcome"]["measurement"]["heart_rate_bpm"].as_f64(),
        Some(67.0)
    );
    assert_eq!(
        days[1]["outcome"]["measurement"]["entered_time_zone"].as_str(),
        Some(ZONE)
    );

    assert_eq!(days[2]["tracking_date"], "2026-12-08");
    assert_eq!(days[2]["outcome"]["status"], "missing");
}

#[tokio::test]
async fn the_trend_route_marks_a_checkpoint_that_waits_for_a_decision() {
    let (app, _) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let first = pair(&app, &api_cookie, &api_token, "Caregiver phone A").await;
    let second = pair(&app, &api_cookie, &api_token, "Caregiver phone B").await;
    upload(
        &app,
        &first,
        vec![revision(
            FIRST_READING,
            "2026-12-07",
            "morning_quiet",
            97.5,
            67,
        )],
    )
    .await;
    upload(
        &app,
        &second,
        vec![revision(
            SECOND_READING,
            "2026-12-07",
            "morning_quiet",
            96.5,
            67,
        )],
    )
    .await;

    let (status, body) = api_trends(
        &app,
        &api_cookie,
        "/?from=2026-12-07&through=2026-12-07&checkpoint_id=morning_quiet",
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let outcome = &body["days"][0]["outcome"];
    assert_eq!(outcome["status"], "needs_review");
    assert!(
        outcome.get("measurement").is_none(),
        "a checkpoint that waits for a decision carries no measurement"
    );
    assert!(
        outcome.get("source").is_none(),
        "a checkpoint that waits for a decision carries no source"
    );
}

#[tokio::test]
async fn the_trend_route_reports_a_discarded_checkpoint() {
    let (app, _) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let first = pair(&app, &api_cookie, &api_token, "Caregiver phone A").await;
    let second = pair(&app, &api_cookie, &api_token, "Caregiver phone B").await;
    upload(
        &app,
        &first,
        vec![revision(
            FIRST_READING,
            "2026-12-07",
            "morning_quiet",
            97.5,
            67,
        )],
    )
    .await;
    upload(
        &app,
        &second,
        vec![revision(
            SECOND_READING,
            "2026-12-07",
            "morning_quiet",
            96.5,
            67,
        )],
    )
    .await;
    let record_id = record_of(&app, &api_cookie, "2026-12-07").await;
    decide(
        &app,
        &api_cookie,
        &api_token,
        &record_id,
        serde_json::json!({ "action": "discard_all" }),
    )
    .await;

    let (status, body) = api_trends(
        &app,
        &api_cookie,
        "/?from=2026-12-07&through=2026-12-07&checkpoint_id=morning_quiet",
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let outcome = &body["days"][0]["outcome"];
    assert_eq!(outcome["status"], "discarded");
    assert!(
        outcome.get("measurement").is_none(),
        "a discarded checkpoint carries no measurement"
    );
}

#[tokio::test]
async fn the_trend_route_names_a_manual_replacement() {
    let (app, _) = harness().await;
    let (api_cookie, api_token) = api_sign_in(&app).await;
    let first = pair(&app, &api_cookie, &api_token, "Caregiver phone A").await;
    let second = pair(&app, &api_cookie, &api_token, "Caregiver phone B").await;
    upload(
        &app,
        &first,
        vec![revision(
            FIRST_READING,
            "2026-12-07",
            "morning_quiet",
            97.5,
            67,
        )],
    )
    .await;
    upload(
        &app,
        &second,
        vec![revision(
            SECOND_READING,
            "2026-12-07",
            "morning_quiet",
            96.5,
            67,
        )],
    )
    .await;
    let record_id = record_of(&app, &api_cookie, "2026-12-07").await;
    decide(
        &app,
        &api_cookie,
        &api_token,
        &record_id,
        serde_json::json!({
            "action": "enter_replacement",
            "measurement": {
                "spo2_percent": 98,
                "heart_rate_bpm": 86,
                "measured_at": "2026-12-07T00:32:00Z",
                "entered_time_zone": ZONE,
                "entered_offset_minutes": 480
            }
        }),
    )
    .await;

    let (status, body) = api_trends(
        &app,
        &api_cookie,
        "/?from=2026-12-07&through=2026-12-07&checkpoint_id=morning_quiet",
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let outcome = &body["days"][0]["outcome"];
    assert_eq!(outcome["status"], "accepted");
    assert_eq!(outcome["source"], "manual");
    assert_eq!(
        outcome["measurement"]["spo2_percent"].as_f64(),
        Some(98.0),
        "the replacement carries its own values"
    );
}

#[tokio::test]
async fn the_trend_route_answers_only_for_the_operator() {
    let (app, _) = harness().await;

    let response = app
        .clone()
        .oneshot(
            Request::get(
                "/api/v1/admin/trends?from=2026-12-07&through=2026-12-07&checkpoint_id=morning_quiet",
            )
            .body(Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_trend_route_refuses_a_request_it_cannot_use() {
    let (app, _) = harness().await;
    let (api_cookie, _) = api_sign_in(&app).await;

    let (status, _) = api_trends(
        &app,
        &api_cookie,
        "/?from=2026-12-07&through=2026-12-07&checkpoint_id=bedtime",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "the checkpoint is unknown");

    let (status, _) = api_trends(&app, &api_cookie, "/?from=2026-12-07&through=2026-12-07").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "the checkpoint is missing");

    let (status, _) = api_trends(
        &app,
        &api_cookie,
        "/?from=2026-12-08&through=2026-12-07&checkpoint_id=morning_quiet",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "the range ends before it starts"
    );

    let (status, _) = api_trends(
        &app,
        &api_cookie,
        "/?from=2024-01-01&through=2026-12-07&checkpoint_id=morning_quiet",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "the range covers more than 366 days"
    );
}
