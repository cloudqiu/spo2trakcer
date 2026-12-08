//! The operator routes of the dashboard.
//!
//! Every route under `/admin` needs a browser session, and every write needs the
//! session-bound write token as well, so a page that is not the dashboard cannot act for
//! the operator. A path that has no route yet answers like a refused session, so an
//! unauthenticated client cannot learn which operator routes exist.

use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, post};
use axum::{Json, Router};
use chrono::SecondsFormat;
use serde::{Deserialize, Serialize};

use crate::adapters::http::{pairing_failure, problem, ApiState};
use crate::application::auth;
use crate::application::pairing::Pairing;
use crate::application::ports::StoredSession;

/// The name of the cookie that carries the session.
pub const SESSION_COOKIE: &str = "tracker_session";

/// The name of the header that carries the write token.
pub const CSRF_HEADER: &str = "x-csrf-token";

/// The session of an operator.
#[derive(Clone, Debug)]
pub struct AdminSession {
    pub id: String,
    pub csrf_token_hash: String,
    pub expires_at: chrono::DateTime<chrono::Utc>,
}

/// Builds the operator routes.
pub fn router(state: ApiState) -> Router {
    Router::new()
        .route("/sessions", post(sign_in))
        .route("/session", delete(sign_out))
        .route("/pairing-codes", post(issue_pairing_code))
        .route("/devices/{device_id}", delete(revoke_device))
        .fallback(unknown_path)
        .with_state(state)
}

/// The body the dashboard sends to sign in.
#[derive(Deserialize)]
pub struct SignInRequest {
    pub username: String,
    pub password: String,
}

/// The body the dashboard receives after signing in.
#[derive(Serialize)]
pub struct SessionResponse {
    /// The write token the dashboard sends with every write.
    pub csrf_token: String,
    pub expires_at: String,
}

async fn sign_in(State(state): State<ApiState>, Json(request): Json<SignInRequest>) -> Response {
    if !state.admin_enabled {
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            Some("the dashboard has no operator credential".to_string()),
        );
    }

    let operator = match state.sessions.load_operator(request.username.clone()).await {
        Ok(Some(operator)) => operator,
        Ok(None) => {
            return problem(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                Some("the operator is unknown".to_string()),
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

    if !auth::verify_password(&operator.password_hash, &request.password) {
        return problem(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            Some("the password is wrong".to_string()),
        );
    }

    let now = state.clock.now();
    let token = auth::new_token();
    let csrf_token = auth::new_token();
    let session = StoredSession {
        id: uuid::Uuid::new_v4().to_string(),
        operator_id: operator.id,
        token_hash: auth::hash_token(&token),
        csrf_token_hash: auth::hash_token(&csrf_token),
        created_at: now,
        expires_at: auth::expires_at(now),
        revoked_at: None,
    };

    if let Err(failure) = state.sessions.save_session(session).await {
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            Some(failure.reason),
        );
    }

    let body = Json(SessionResponse {
        csrf_token,
        expires_at: auth::expires_at(now).to_rfc3339_opts(SecondsFormat::Millis, true),
    });
    let mut response = (StatusCode::OK, body).into_response();
    response
        .headers_mut()
        .insert(header::SET_COOKIE, session_cookie(&token).parse().unwrap());
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

async fn sign_out(State(state): State<ApiState>, headers: HeaderMap, method: Method) -> Response {
    let session = match require_session(&state, &headers, &method).await {
        Ok(session) => session,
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

    let mut response = StatusCode::NO_CONTENT.into_response();
    response
        .headers_mut()
        .insert(header::SET_COOKIE, cleared_cookie().parse().unwrap());
    response
}

/// The pairing payload the dashboard renders as a QR code.
#[derive(Serialize)]
pub struct PairingQrBody {
    pub version: u8,
    pub endpoint: String,
    pub server_key_sha256: String,
    pub pairing_code: String,
    pub expires_at: String,
}

/// Issues a short-lived pairing code for the dashboard.
async fn issue_pairing_code(
    State(state): State<ApiState>,
    headers: HeaderMap,
    method: Method,
) -> Response {
    if let Err(refusal) = require_session(&state, &headers, &method).await {
        return refusal;
    }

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

    let body = Json(PairingQrBody {
        version: qr.version(),
        endpoint: qr.endpoint().to_string(),
        server_key_sha256: qr.server_key_sha256().to_string(),
        pairing_code: qr.pairing_code().to_string(),
        expires_at: qr.expires_at().to_rfc3339_opts(SecondsFormat::Millis, true),
    });
    let mut response = (StatusCode::CREATED, body).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

/// Revokes the credential of a device and keeps its history.
async fn revoke_device(
    State(state): State<ApiState>,
    Path(device_id): Path<String>,
    headers: HeaderMap,
    method: Method,
) -> Response {
    if let Err(refusal) = require_session(&state, &headers, &method).await {
        return refusal;
    }

    let pairing = Pairing::new(state.devices.clone());
    match pairing.revoke(&device_id, state.clock.now()).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => problem(
            StatusCode::NOT_FOUND,
            "not_found",
            Some("the device is unknown".to_string()),
        ),
        Err(failure) => pairing_failure(failure),
    }
}

/// Answers for an operator path that has no route.
///
/// The path stays hidden from a client without a session, so the dashboard cannot be
/// mapped from the outside.
async fn unknown_path(
    State(state): State<ApiState>,
    headers: HeaderMap,
    method: Method,
) -> Response {
    match require_session(&state, &headers, &method).await {
        Ok(_) => problem(
            StatusCode::NOT_FOUND,
            "not_found",
            Some("the operator route is unknown".to_string()),
        ),
        Err(refusal) => refusal,
    }
}

/// Finds the session of a request, or the reason the request is refused.
///
/// Every operator route starts with this call, so a route cannot be added without the
/// session check.
pub async fn require_session(
    state: &ApiState,
    headers: &HeaderMap,
    method: &Method,
) -> Result<AdminSession, Response> {
    let token = match cookie_value(headers, SESSION_COOKIE) {
        Some(token) => token,
        None => {
            return Err(problem(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                Some("the session cookie is missing".to_string()),
            ))
        }
    };

    let session = match state.sessions.load_session(auth::hash_token(&token)).await {
        Ok(Some(session)) => session,
        Ok(None) => {
            return Err(problem(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                Some("the session is unknown".to_string()),
            ))
        }
        Err(failure) => {
            return Err(problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "temporarily_unavailable",
                Some(failure.reason),
            ))
        }
    };

    if !auth::is_usable(&session, state.clock.now()) {
        return Err(problem(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            Some("the session ended".to_string()),
        ));
    }

    if is_write(method) {
        let presented = headers
            .get(CSRF_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let allowed = match presented {
            Some(presented) => auth::matches_secret(&session.csrf_token_hash, &presented),
            None => false,
        };
        if !allowed {
            return Err(problem(
                StatusCode::FORBIDDEN,
                "forbidden",
                Some("the write token does not belong to the session".to_string()),
            ));
        }
    }

    Ok(AdminSession {
        id: session.id,
        csrf_token_hash: session.csrf_token_hash,
        expires_at: session.expires_at,
    })
}

/// Reports whether the request changes the stored state.
fn is_write(method: &Method) -> bool {
    matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    )
}

/// Reads one cookie out of the request.
fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find_map(|header| {
            header
                .split(';')
                .filter_map(|pair| pair.trim().split_once('='))
                .find_map(|(key, value)| {
                    if key == name {
                        Some(value.to_string())
                    } else {
                        None
                    }
                })
        })
}

/// The cookie that carries the session.
fn session_cookie(token: &str) -> String {
    format!(
        "{SESSION_COOKIE}={token}; HttpOnly; SameSite=Strict; Secure; Path=/; Max-Age={}",
        auth::SESSION_LIFETIME_HOURS * 3600
    )
}

/// The cookie that ends the session.
fn cleared_cookie() -> String {
    format!("{SESSION_COOKIE}=; HttpOnly; SameSite=Strict; Secure; Path=/; Max-Age=0")
}
