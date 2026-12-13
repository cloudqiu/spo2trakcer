//! The two-phone workflow of the LAN backend.
//!
//! Two caregivers record the same subject from two phones. The scenario of this
//! file is the one the acceptance checklist of the runbook describes: both
//! phones pair with the same backend, one of them sends the same batch twice,
//! they disagree about three checkpoints and the operator resolves them in the
//! three ways the contract knows. The trends answer with the same three
//! outcomes, and the whole workflow survives a restart of the service.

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
const PHONE_A: &str = "Caregiver phone A";
const PHONE_B: &str = "Caregiver phone B";

/// The days of the scenario.
const DAYS: [&str; 3] = ["2026-12-07", "2026-12-08", "2026-12-09"];

/// The checkpoint the two phones disagree about.
const CHECKPOINT: &str = "morning_quiet";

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

/// Issues a pairing code and returns its payload.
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

/// Claims a pairing code and returns the enrollment of the phone.
async fn enrollment(app: &Router, cookie: &str, token: &str, label: &str) -> serde_json::Value {
    let payload = issue_code(app, cookie, token).await;
    let code = payload["pairing_code"]
        .as_str()
        .expect("a pairing code")
        .to_string();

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
    serde_json::from_slice(&body).expect("the body is an enrollment")
}

/// Pairs a phone and returns its device id and its upload credential.
async fn pair(app: &Router, cookie: &str, token: &str, label: &str) -> (String, String) {
    let enrollment = enrollment(app, cookie, token, label).await;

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

/// The identity of a reading of the scenario.
fn reading_id(day: usize, phone: usize) -> String {
    format!("30000000-0000-4000-8000-{:08}{:02}{:02}", 0, day + 1, phone)
}

/// One reading revision of a batch.
fn revision(
    reading: &str,
    tracking_date: &str,
    checkpoint_id: &str,
    spo2: f64,
    beats: i64,
) -> serde_json::Value {
    serde_json::json!({
        "reading_id": reading,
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

/// Sends a batch of readings with the credential of a phone.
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
    let body = to_bytes(response.into_body(), 16384).await.unwrap();
    let value = serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
    (status, value)
}

/// The status of the first receipt of a batch.
fn receipt_status(answer: &serde_json::Value) -> String {
    answer["receipts"][0]["status"]
        .as_str()
        .expect("a receipt")
        .to_string()
}

/// The checkpoints that wait for a decision.
async fn conflicts(app: &Router, cookie: &str, from: &str, through: &str) -> serde_json::Value {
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

    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 16384).await.unwrap();
    serde_json::from_slice(&body).expect("the list of the conflicts")
}

/// The state of a checkpoint.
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

/// Records a decision on a checkpoint.
async fn decide(
    app: &Router,
    cookie: &str,
    token: &str,
    record_id: &str,
    selection: serde_json::Value,
) -> serde_json::Value {
    let view = checkpoint(app, cookie, record_id).await;
    let version = view["review_version"]
        .as_str()
        .expect("a review version")
        .to_string();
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

/// The candidate of a phone in a checkpoint.
fn candidate_of(view: &serde_json::Value, label: &str) -> String {
    view["candidates"]
        .as_array()
        .expect("a list of candidates")
        .iter()
        .find(|candidate| candidate["device_label"] == label)
        .expect("the candidate of the phone")["candidate_id"]
        .as_str()
        .expect("a candidate id")
        .to_string()
}

/// The trend series of the versioned API.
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

/// The outcome of one day of the trends.
fn outcome_of(series: &serde_json::Value, day: usize) -> serde_json::Value {
    series["days"][day]["outcome"].clone()
}

/// Makes the two phones disagree about the checkpoint of every day.
///
/// The phones disagree on purpose, so the backend asks for a decision on every
/// day of the scenario. The record ids of the checkpoints are returned in the
/// order of the days.
async fn disagree(app: &Router, cookie: &str, first: &str, second: &str) -> Vec<String> {
    for (day, date) in DAYS.iter().enumerate() {
        let (status, _) = upload(
            app,
            first,
            vec![revision(&reading_id(day, 1), date, CHECKPOINT, 97.5, 67)],
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, _) = upload(
            app,
            second,
            vec![revision(&reading_id(day, 2), date, CHECKPOINT, 96.5, 67)],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    let list = conflicts(app, cookie, DAYS[0], DAYS[DAYS.len() - 1]).await;
    let entries = list["conflicts"].as_array().expect("a list of conflicts");
    assert_eq!(entries.len(), DAYS.len(), "every day waits for a decision");

    entries
        .iter()
        .map(|entry| {
            entry["checkpoint_record_id"]
                .as_str()
                .expect("a checkpoint record")
                .to_string()
        })
        .collect()
}

/// Counts the rows of a table.
async fn count(pool: &SqlitePool, table: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(&format!("SELECT COUNT(*) FROM {table}"))
        .fetch_one(pool)
        .await
        .unwrap_or_else(|failure| panic!("the table {table} can be counted: {failure}"))
}

#[tokio::test]
async fn two_phones_pair_with_the_same_backend() {
    let (app, _) = harness().await;
    let (cookie, token) = api_sign_in(&app).await;

    let payload = issue_code(&app, &cookie, &token).await;
    assert_eq!(payload["version"], 1);
    assert_eq!(payload["endpoint"], "https://192.168.1.42:8443/api/v1");
    assert_eq!(payload["server_key_sha256"], FINGERPRINT);

    let first = enrollment(&app, &cookie, &token, PHONE_A).await;
    let second = enrollment(&app, &cookie, &token, PHONE_B).await;

    let device_a = first["device_id"].as_str().expect("a device id");
    let device_b = second["device_id"].as_str().expect("a device id");
    let token_a = first["upload_token"].as_str().expect("an upload token");
    let token_b = second["upload_token"].as_str().expect("an upload token");

    assert_ne!(device_a, device_b, "every phone is a device of its own");
    assert_ne!(token_a, token_b, "every phone has a credential of its own");

    // Both phones read the same subject, because both care for the same person.
    assert_eq!(
        first["subject_id"], second["subject_id"],
        "both phones care for the same person"
    );
    assert_eq!(first["subject_time_zone"], ZONE);
}

#[tokio::test]
async fn a_repeated_batch_adds_no_second_reading() {
    let (app, pool) = harness().await;
    let (cookie, token) = api_sign_in(&app).await;
    let (_, phone) = pair(&app, &cookie, &token, PHONE_A).await;

    let batch = vec![revision(&reading_id(0, 1), DAYS[0], CHECKPOINT, 97.5, 67)];

    let (status, answer) = upload(&app, &phone, batch.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(receipt_status(&answer), "stored");
    assert_eq!(
        answer["checkpoints"][0]["status"], "accepted",
        "the checkpoint holds the reading of the phone"
    );

    // The phone did not learn that the batch arrived, so it sends it again.
    let (status, answer) = upload(&app, &phone, batch).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        receipt_status(&answer),
        "duplicate",
        "the very same revision is answered as a duplicate"
    );

    assert_eq!(count(&pool, "readings").await, 1, "one reading is stored");
    assert_eq!(
        count(&pool, "reading_revisions").await,
        1,
        "the revision is stored once"
    );

    let (status, series) = api_trends(
        &app,
        &cookie,
        "/?from=2026-12-07&through=2026-12-07&checkpoint_id=morning_quiet",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(outcome_of(&series, 0)["status"], "accepted");
    assert_eq!(
        outcome_of(&series, 0)["measurement"]["spo2_percent"].as_f64(),
        Some(97.5)
    );
}

#[tokio::test]
async fn a_phone_without_a_credential_is_refused() {
    let (app, pool) = harness().await;
    let (cookie, token) = api_sign_in(&app).await;
    let (_, phone) = pair(&app, &cookie, &token, PHONE_A).await;

    let batch = vec![revision(&reading_id(0, 1), DAYS[0], CHECKPOINT, 97.5, 67)];

    let (status, _) = upload(&app, &phone, batch.clone()).await;
    assert_eq!(status, StatusCode::OK);

    // The credential of the phone is unknown, so the backend takes nothing.
    let (status, problem) = upload(&app, "not-a-credential", batch).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(problem["code"], "unauthorized");

    assert_eq!(count(&pool, "readings").await, 1, "one reading is stored");
}

#[tokio::test]
async fn the_three_outcomes_of_a_review_appear_in_the_trends() {
    let (app, _) = harness().await;
    let (cookie, token) = api_sign_in(&app).await;
    let (_, phone_a) = pair(&app, &cookie, &token, PHONE_A).await;
    let (_, phone_b) = pair(&app, &cookie, &token, PHONE_B).await;

    let records = disagree(&app, &cookie, &phone_a, &phone_b).await;

    // The operator keeps the reading of the first phone.
    let view = checkpoint(&app, &cookie, &records[0]).await;
    let candidate = candidate_of(&view, PHONE_A);
    let answer = decide(
        &app,
        &cookie,
        &token,
        &records[0],
        serde_json::json!({ "action": "keep_candidate", "candidate_id": candidate }),
    )
    .await;
    assert_eq!(answer["outcome"]["status"], "accepted");
    assert_eq!(answer["outcome"]["source"], "device");

    // The operator discards the readings of the second day.
    let answer = decide(
        &app,
        &cookie,
        &token,
        &records[1],
        serde_json::json!({ "action": "discard_all" }),
    )
    .await;
    assert_eq!(answer["outcome"]["status"], "discarded");

    // The operator enters a reading of their own for the third day.
    let answer = decide(
        &app,
        &cookie,
        &token,
        &records[2],
        serde_json::json!({
            "action": "enter_replacement",
            "measurement": {
                "spo2_percent": 98.0,
                "heart_rate_bpm": 86,
                "measured_at": "2026-12-09T00:32:00Z",
                "entered_time_zone": ZONE,
                "entered_offset_minutes": 480
            }
        }),
    )
    .await;
    assert_eq!(answer["outcome"]["status"], "accepted");
    assert_eq!(answer["outcome"]["source"], "manual");

    let (status, series) = api_trends(
        &app,
        &cookie,
        "/?from=2026-12-07&through=2026-12-09&checkpoint_id=morning_quiet",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(series["days"].as_array().expect("a list of days").len(), 3);

    assert_eq!(outcome_of(&series, 0)["status"], "accepted");
    assert_eq!(outcome_of(&series, 0)["source"], "device");
    assert_eq!(
        outcome_of(&series, 0)["measurement"]["spo2_percent"].as_f64(),
        Some(97.5),
        "the kept reading is the one of the phone"
    );

    assert_eq!(outcome_of(&series, 1)["status"], "discarded");
    assert!(
        outcome_of(&series, 1).get("measurement").is_none(),
        "a discarded checkpoint carries no measurement"
    );

    assert_eq!(outcome_of(&series, 2)["status"], "accepted");
    assert_eq!(outcome_of(&series, 2)["source"], "manual");
    assert_eq!(
        outcome_of(&series, 2)["measurement"]["spo2_percent"].as_f64(),
        Some(98.0),
        "the replacement carries its own values"
    );

    // The graphs of the dashboard answer with the same three outcomes.
    let cookie = dashboard_sign_in(&app).await;
    let (status, body) = page(
        &app,
        &cookie,
        "/dashboard/trends?from=2026-12-07&through=2026-12-09&checkpoint=morning_quiet",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let data = chart_data(&body);
    let series = data["series"].as_array().expect("a list of series");
    assert_eq!(series.len(), 1, "only the chosen checkpoint is shown");
    assert_eq!(
        values(&series[0], "spo2"),
        vec![Some(97.5), None, Some(98.0)],
        "the discarded day is a gap of the graph"
    );
}

#[tokio::test]
async fn the_workflow_survives_a_restart_of_the_backend() {
    let directory = std::path::Path::new("target").join("two-phones");
    std::fs::create_dir_all(&directory).expect("the test directory is created");
    let path = directory.join(format!("spo2-{}.sqlite3", uuid::Uuid::new_v4()));

    let store = Store::open(&path).await.expect("the database opens");
    let app = app_with(store).await;
    let (cookie, token) = api_sign_in(&app).await;
    let (_, phone_a) = pair(&app, &cookie, &token, PHONE_A).await;
    let (_, phone_b) = pair(&app, &cookie, &token, PHONE_B).await;

    let records = disagree(&app, &cookie, &phone_a, &phone_b).await;
    let view = checkpoint(&app, &cookie, &records[0]).await;
    let candidate = candidate_of(&view, PHONE_A);
    decide(
        &app,
        &cookie,
        &token,
        &records[0],
        serde_json::json!({ "action": "keep_candidate", "candidate_id": candidate }),
    )
    .await;
    decide(
        &app,
        &cookie,
        &token,
        &records[1],
        serde_json::json!({ "action": "discard_all" }),
    )
    .await;

    // The service stops and starts again with the same database.
    drop(app);

    let store = Store::open(&path).await.expect("the database opens again");
    let app = app_with(store).await;
    let (cookie, _) = api_sign_in(&app).await;

    let (status, series) = api_trends(
        &app,
        &cookie,
        "/?from=2026-12-07&through=2026-12-09&checkpoint_id=morning_quiet",
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    assert_eq!(outcome_of(&series, 0)["status"], "accepted");
    assert_eq!(outcome_of(&series, 0)["source"], "device");
    assert_eq!(outcome_of(&series, 1)["status"], "discarded");
    assert_eq!(
        outcome_of(&series, 2)["status"],
        "needs_review",
        "the day without a decision waits for one"
    );

    let view = checkpoint(&app, &cookie, &records[0]).await;
    assert_eq!(
        view["decisions"]
            .as_array()
            .expect("a list of decisions")
            .len(),
        1,
        "the decision survives the restart"
    );
}
