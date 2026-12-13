use std::sync::Arc;
use std::time::Duration;

use axum_server::tls_rustls::RustlsConfig;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use spo2_tracker_backend::adapters::http::{api_router, dashboard, router, ApiState};
use spo2_tracker_backend::adapters::persistence::devices::SqliteDeviceStore;
use spo2_tracker_backend::adapters::persistence::identity::SqliteIdentityStore;
use spo2_tracker_backend::adapters::persistence::ingestion::SqliteIngestionStore;
use spo2_tracker_backend::adapters::persistence::review::SqliteReviewStore;
use spo2_tracker_backend::adapters::persistence::sessions::SqliteSessionStore;
use spo2_tracker_backend::adapters::persistence::{SqliteReadinessProbe, Store};
use spo2_tracker_backend::adapters::tls;
use spo2_tracker_backend::application::auth;
use spo2_tracker_backend::application::ports::{
    Clock, DeviceStore, IdentityStore, SessionStore, StoredCertificate, StoredIdentity,
    StoredOperator, StoredSubject, SystemClock,
};
use spo2_tracker_backend::{config::ServerConfig, telemetry};
use uuid::Uuid;

type Failure = Box<dyn std::error::Error + Send + Sync>;

#[tokio::main]
async fn main() -> Result<(), Failure> {
    // The reason of a refused configuration is written as it is, so the operator
    // knows what to change.
    let config = match ServerConfig::from_env() {
        Ok(config) => config,
        Err(failure) => {
            eprintln!("the configuration was refused: {failure}");
            std::process::exit(2);
        }
    };
    telemetry::init(config.log_filter())?;

    let store = Store::open(config.database_path()).await?;
    let clock = SystemClock;
    let identity_store = SqliteIdentityStore::new(store.pool().clone());
    let session_store = SqliteSessionStore::new(store.pool().clone());
    let device_store = SqliteDeviceStore::new(store.pool().clone());
    let ingestion_store = SqliteIngestionStore::new(store.pool().clone());
    let review_store = SqliteReviewStore::new(store.pool().clone());

    let identity = ensure_identity(&identity_store, clock.now()).await?;
    let material = load_material(&config, &identity_store, &identity, clock.now()).await?;
    let admin_enabled = ensure_operator(&session_store, &config, clock.now()).await?;
    ensure_subject(&device_store, &config, clock.now()).await?;

    let api_state = ApiState {
        sessions: Arc::new(session_store),
        identities: Arc::new(identity_store),
        devices: Arc::new(device_store),
        ingestion: Arc::new(ingestion_store),
        review: Arc::new(review_store),
        endpoint: config.advertised_endpoint(),
        server_key_sha256: tls::server_key_fingerprint(&material.private_key_pem)?,
        admin_enabled,
        clock: Arc::new(clock),
    };

    let probe = SqliteReadinessProbe::new(store.pool().clone());
    let app = router(probe)
        .nest("/api/v1", api_router(api_state.clone()))
        .nest("/dashboard", dashboard::router(api_state));

    let rustls = tls::rustls_config(&material.certificate_pem, &material.private_key_pem)?;
    let address = config.bind_address();
    let handle = axum_server::Handle::new();
    let server = axum_server::bind_rustls(address, RustlsConfig::from_config(rustls))
        .handle(handle.clone())
        .serve(app.into_make_service());

    tracing::info!(
        address = %address,
        advertised_host = %config.advertised_host(),
        instance_id = %identity.instance_id,
        "SpO₂ tracker backend listening"
    );

    tokio::select! {
        result = server => result?,
        _ = shutdown_signal() => {
            handle.graceful_shutdown(Some(Duration::from_secs(5)));
        }
    }
    Ok(())
}

/// Loads the identity of this backend, creating it the first time.
async fn ensure_identity(
    store: &SqliteIdentityStore,
    now: DateTime<Utc>,
) -> Result<StoredIdentity, Failure> {
    if let Some(identity) = store.load_identity().await? {
        return Ok(identity);
    }

    let identity = StoredIdentity {
        instance_id: Uuid::new_v4().to_string(),
        private_key_pem: tls::new_private_key()?,
        created_at: now,
    };
    store.save_identity(identity.clone()).await?;
    tracing::info!(instance_id = %identity.instance_id, "the backend identity was created");
    Ok(identity)
}

/// Loads the TLS material of the listener.
///
/// A certificate from a certificate authority is obtained and renewed by a client on the
/// host, because the service has no client of its own for the challenges of the authority.
/// So the files of that client are read at every start. Without them the service issues a
/// certificate for itself, as it did before.
async fn load_material(
    config: &ServerConfig,
    store: &SqliteIdentityStore,
    identity: &StoredIdentity,
    now: DateTime<Utc>,
) -> Result<tls::TlsMaterial, Failure> {
    if let (Some(certificate_path), Some(private_key_path)) =
        (config.certificate_path(), config.private_key_path())
    {
        match tls::read_material(certificate_path, private_key_path) {
            Ok(material) => {
                tracing::info!(
                    certificate = %certificate_path.display(),
                    private_key = %private_key_path.display(),
                    certificates = material.certificate_count,
                    "the listener serves the certificate that the client of the authority wrote"
                );
                warn_when_the_key_moved(identity, &material.private_key_pem)?;
                return Ok(material);
            }
            // The client that writes the files repairs a missing or half written one on its
            // next run, so the service keeps answering with the certificate of the instance
            // instead of staying down until somebody looks at the host.
            Err(error) => tracing::warn!(
                certificate = %certificate_path.display(),
                private_key = %private_key_path.display(),
                reason = %error,
                "the configured certificate could not be used, so the certificate of the instance is served"
            ),
        }
    }

    let certificate = ensure_certificate(store, identity, config.advertised_host(), now).await?;
    Ok(tls::TlsMaterial::from_texts(
        &certificate.certificate_pem,
        &identity.private_key_pem,
    )?)
}

/// Warns when the served key is not the key of the instance.
///
/// A phone pins the key of the certificate it was paired with. A certificate for another key
/// still serves, but the phones have to be paired again, which the operator has to know.
fn warn_when_the_key_moved(
    identity: &StoredIdentity,
    private_key_pem: &str,
) -> Result<(), Failure> {
    let served = tls::server_key_fingerprint(private_key_pem)?;
    let paired = tls::server_key_fingerprint(&identity.private_key_pem)?;
    if served != paired {
        tracing::warn!(
            served_key_sha256 = %served,
            instance_key_sha256 = %paired,
            "the certificate does not carry the key of this instance, so a phone that was paired before has to be paired again"
        );
    }
    Ok(())
}

/// Loads the certificate for the advertised host, issuing it when it is missing or old.
///
/// The key belongs to the instance, so a new address keeps the same identity and only the
/// certificate changes.
async fn ensure_certificate(
    store: &SqliteIdentityStore,
    identity: &StoredIdentity,
    host: &str,
    now: DateTime<Utc>,
) -> Result<StoredCertificate, Failure> {
    if let Some(certificate) = store.load_certificate(host.to_string()).await? {
        if certificate.expires_at > now + ChronoDuration::days(1) {
            return Ok(certificate);
        }
    }

    let certificate =
        tls::issue_certificate(&identity.instance_id, host, &identity.private_key_pem, now)?;
    store.save_certificate(certificate.clone()).await?;
    tracing::info!(
        subject_host = %certificate.subject_host,
        expires_at = %certificate.expires_at,
        "the certificate for the advertised address was issued"
    );
    Ok(certificate)
}

/// Makes sure the shared subject exists, so a phone can be paired with it.
async fn ensure_subject(
    store: &SqliteDeviceStore,
    config: &ServerConfig,
    now: DateTime<Utc>,
) -> Result<StoredSubject, Failure> {
    if let Some(subject) = store.load_subject().await? {
        return Ok(subject);
    }

    let subject = StoredSubject {
        id: Uuid::new_v4().to_string(),
        tracking_time_zone: config.subject_time_zone().to_string(),
        created_at: now,
    };
    store.save_subject(subject.clone()).await?;
    tracing::info!(
        subject_id = %subject.id,
        tracking_time_zone = %subject.tracking_time_zone,
        "the shared subject was created"
    );
    Ok(subject)
}

/// Keeps the operator credential in step with the configured password.
async fn ensure_operator(
    store: &SqliteSessionStore,
    config: &ServerConfig,
    now: DateTime<Utc>,
) -> Result<bool, Failure> {
    let Some(password) = config.admin_password() else {
        tracing::warn!("no operator password is configured, the dashboard stays closed");
        return Ok(false);
    };

    let stored = store
        .load_operator(config.admin_username().to_string())
        .await?;
    let operator = match stored {
        Some(operator) if auth::verify_password(&operator.password_hash, password) => operator,
        _ => {
            let operator = StoredOperator {
                id: "primary".to_string(),
                username: config.admin_username().to_string(),
                password_hash: auth::hash_password(password)?,
                updated_at: now,
            };
            store.save_operator(operator.clone()).await?;
            // The sessions of the old password end with it.
            store.revoke_all_sessions(now).await?;
            tracing::info!("the operator credential was stored and the old sessions ended");
            operator
        }
    };

    tracing::info!(username = %operator.username, "the operator credential is ready");
    Ok(true)
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install the Ctrl+C handler");
    };

    #[cfg(unix)]
    {
        let terminate = async {
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .expect("failed to install the SIGTERM handler")
                .recv()
                .await;
        };

        tokio::select! {
            _ = ctrl_c => {}
            _ = terminate => {}
        }
    }

    #[cfg(not(unix))]
    ctrl_c.await;
}
