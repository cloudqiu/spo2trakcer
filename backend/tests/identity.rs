//! The identity of the backend and the certificate it serves.

use std::io::ErrorKind;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::routing::get;
use axum::Router;
use chrono::Utc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use uuid::Uuid;

use spo2_tracker_backend::adapters::persistence::identity::SqliteIdentityStore;
use spo2_tracker_backend::adapters::persistence::Store;
use spo2_tracker_backend::adapters::tls;
use spo2_tracker_backend::application::ports::{IdentityStore, StoredIdentity};

/// A database file that is removed when the test ends.
struct TemporaryDatabase {
    path: std::path::PathBuf,
}

impl TemporaryDatabase {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("spo2-identity-{}.sqlite3", Uuid::new_v4()));
        Self { path }
    }
}

impl Drop for TemporaryDatabase {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let mut path = self.path.clone().into_os_string();
            path.push(suffix);
            let _ = std::fs::remove_file(std::path::PathBuf::from(path));
        }
    }
}

#[tokio::test]
async fn the_identity_survives_a_recreated_container() {
    let database = TemporaryDatabase::new();

    let instance_id = {
        let store = Store::open(&database.path).await.expect("the store opens");
        let identities = SqliteIdentityStore::new(store.pool().clone());
        let identity = StoredIdentity {
            instance_id: Uuid::new_v4().to_string(),
            private_key_pem: tls::new_private_key().expect("a key"),
            created_at: Utc::now(),
        };
        identities
            .save_identity(identity.clone())
            .await
            .expect("the identity is stored");
        identity.instance_id
    };

    let store = Store::open(&database.path)
        .await
        .expect("the store opens again");
    let identities = SqliteIdentityStore::new(store.pool().clone());
    let identity = identities
        .load_identity()
        .await
        .expect("the identity is readable")
        .expect("the identity is kept");

    assert_eq!(identity.instance_id, instance_id);
    assert!(!identity.private_key_pem.is_empty());
}

#[tokio::test]
async fn the_certificate_covers_the_advertised_address() {
    let key = tls::new_private_key().expect("a key");
    let certificate =
        tls::issue_certificate("instance-1", "127.0.0.1", &key, Utc::now()).expect("a certificate");

    let address = free_address();
    let config = tls::rustls_config(&certificate.certificate_pem, &key).expect("a server config");
    let server = axum_server::bind_rustls(
        address,
        axum_server::tls_rustls::RustlsConfig::from_config(config),
    )
    .serve(
        Router::new()
            .route("/ping", get(|| async { "pong" }))
            .into_make_service(),
    );
    let server = tokio::spawn(server);

    let response = request(address, "127.0.0.1", &certificate.certificate_pem)
        .await
        .expect("the certificate covers the advertised address");
    assert!(response.contains("200 OK"), "{response}");

    server.abort();
}

#[tokio::test]
async fn the_certificate_is_refused_for_another_address() {
    let key = tls::new_private_key().expect("a key");
    let certificate =
        tls::issue_certificate("instance-1", "127.0.0.1", &key, Utc::now()).expect("a certificate");

    let address = free_address();
    let config = tls::rustls_config(&certificate.certificate_pem, &key).expect("a server config");
    let server = axum_server::bind_rustls(
        address,
        axum_server::tls_rustls::RustlsConfig::from_config(config),
    )
    .serve(
        Router::new()
            .route("/ping", get(|| async { "pong" }))
            .into_make_service(),
    );
    let server = tokio::spawn(server);

    let refused = request(address, "192.0.2.7", &certificate.certificate_pem).await;
    assert!(refused.is_err(), "another address is refused");

    server.abort();
}

#[tokio::test]
async fn a_new_address_keeps_the_identity_and_changes_the_certificate() {
    let key = tls::new_private_key().expect("a key");
    let first =
        tls::issue_certificate("instance-1", "127.0.0.1", &key, Utc::now()).expect("a certificate");
    let second =
        tls::issue_certificate("instance-1", "192.0.2.7", &key, Utc::now()).expect("a certificate");

    assert_eq!(first.instance_id, second.instance_id, "the identity stays");
    assert_ne!(
        first.certificate_pem, second.certificate_pem,
        "the certificate changes"
    );
    assert_eq!(first.subject_host, "127.0.0.1");
    assert_eq!(second.subject_host, "192.0.2.7");
}

#[tokio::test]
async fn a_certificate_for_a_new_address_serves_that_address_only() {
    let key = tls::new_private_key().expect("a key");
    let certificate =
        tls::issue_certificate("instance-1", "192.0.2.7", &key, Utc::now()).expect("a certificate");

    let address = free_address();
    let config = tls::rustls_config(&certificate.certificate_pem, &key).expect("a server config");
    let server = axum_server::bind_rustls(
        address,
        axum_server::tls_rustls::RustlsConfig::from_config(config),
    )
    .serve(
        Router::new()
            .route("/ping", get(|| async { "pong" }))
            .into_make_service(),
    );
    let server = tokio::spawn(server);

    let response = request(address, "192.0.2.7", &certificate.certificate_pem)
        .await
        .expect("the certificate covers the new address");
    assert!(response.contains("200 OK"), "{response}");

    let refused = request(address, "127.0.0.1", &certificate.certificate_pem).await;
    assert!(refused.is_err(), "the old address is refused");

    server.abort();
}

/// Finds a free port on the loopback interface.
fn free_address() -> SocketAddr {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
    listener.local_addr().expect("the address of the port")
}

/// Calls the server over TLS with a client that trusts the given certificate.
async fn request(
    address: SocketAddr,
    server_name: &str,
    certificate_pem: &str,
) -> Result<String, String> {
    let mut certificates = std::io::BufReader::new(certificate_pem.as_bytes());
    let chain: Vec<rustls::pki_types::CertificateDer<'static>> =
        rustls_pemfile::certs(&mut certificates)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?;

    let mut roots = rustls::RootCertStore::empty();
    for certificate in chain {
        roots
            .add(certificate)
            .map_err(|error| format!("the certificate is not a trust anchor: {error}"))?;
    }

    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| error.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();

    let connector = TlsConnector::from(Arc::new(config));
    let stream = TcpStream::connect(address)
        .await
        .map_err(|error| format!("the server accepts: {error}"))?;
    let name = rustls::pki_types::ServerName::try_from(server_name.to_string())
        .map_err(|error| format!("the name is usable: {error}"))?;
    let mut connection = connector
        .connect(name, stream)
        .await
        .map_err(|error| format!("the handshake failed: {error}"))?;

    connection
        .write_all(b"GET /ping HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .await
        .map_err(|error| format!("the request is sent: {error}"))?;

    let mut response = String::new();
    match connection.read_to_string(&mut response).await {
        Ok(_) => Ok(response),
        Err(error) if error.kind() == ErrorKind::UnexpectedEof => Ok(response),
        Err(error) => Err(format!("the response is read: {error}")),
    }
}
