//! The TLS material of the LAN listener.
//!
//! The backend issues its own certificate for the address it advertises, so a phone can
//! check that the origin it reached is the one it was told to trust. The key belongs to the
//! instance and never changes, so a new LAN address keeps the same identity.

use std::io::BufReader;
use std::net::IpAddr;
use std::sync::Arc;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use rcgen::{CertificateParams, DistinguishedName, DnType, Ia5String, KeyPair, SanType};
use rustls::pki_types::CertificateDer;
use sha2::{Digest, Sha256};
use time::{Duration as TimeDuration, OffsetDateTime};

use crate::application::ports::StoredCertificate;

/// How long an issued certificate stays valid, in days.
pub const CERTIFICATE_LIFETIME_DAYS: i64 = 365;

/// Why the TLS material could not be prepared.
#[derive(Debug)]
pub enum TlsError {
    Certificate(String),
    Key(String),
    Invalid(String),
}

impl std::fmt::Display for TlsError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TlsError::Certificate(reason) => {
                write!(formatter, "the certificate failed: {reason}")
            }
            TlsError::Key(reason) => write!(formatter, "the private key failed: {reason}"),
            TlsError::Invalid(reason) => {
                write!(formatter, "the advertised address failed: {reason}")
            }
        }
    }
}

impl std::error::Error for TlsError {}

/// Creates the private key of a new instance.
pub fn new_private_key() -> Result<String, TlsError> {
    let key_pair = KeyPair::generate().map_err(|error| TlsError::Key(error.to_string()))?;
    Ok(key_pair.serialize_pem())
}

/// Issues a certificate for the advertised host with the key of the instance.
pub fn issue_certificate(
    instance_id: &str,
    host: &str,
    private_key_pem: &str,
    now: DateTime<Utc>,
) -> Result<StoredCertificate, TlsError> {
    let key_pair =
        KeyPair::from_pem(private_key_pem).map_err(|error| TlsError::Key(error.to_string()))?;
    let mut params = CertificateParams::new(Vec::<String>::new())
        .map_err(|error| TlsError::Certificate(error.to_string()))?;
    params.subject_alt_names = vec![subject_alternative_name(host)?];
    params.distinguished_name = distinguished_name(host);

    let issued = OffsetDateTime::from_unix_timestamp(now.timestamp())
        .map_err(|error| TlsError::Invalid(error.to_string()))?;
    params.not_before = issued - TimeDuration::days(1);
    params.not_after = issued + TimeDuration::days(CERTIFICATE_LIFETIME_DAYS);

    let certificate = params
        .self_signed(&key_pair)
        .map_err(|error| TlsError::Certificate(error.to_string()))?;

    Ok(StoredCertificate {
        subject_host: host.to_string(),
        instance_id: instance_id.to_string(),
        certificate_pem: certificate.pem(),
        issued_at: now,
        expires_at: now + Duration::days(CERTIFICATE_LIFETIME_DAYS),
    })
}

/// The fingerprint of the public key of the backend.
///
/// The phone compares it with the fingerprint of the code it enrolled with, so it can
/// tell a new address of the same backend from another backend.
pub fn server_key_fingerprint(private_key_pem: &str) -> Result<String, TlsError> {
    let key_pair =
        KeyPair::from_pem(private_key_pem).map_err(|error| TlsError::Key(error.to_string()))?;
    let digest = Sha256::digest(key_pair.public_key_der());
    Ok(URL_SAFE_NO_PAD.encode(digest))
}

/// Builds the rustls configuration of the listener.
pub fn rustls_config(
    certificate_pem: &str,
    private_key_pem: &str,
) -> Result<Arc<rustls::ServerConfig>, TlsError> {
    let mut certificates = BufReader::new(certificate_pem.as_bytes());
    let chain: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut certificates)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| TlsError::Certificate(error.to_string()))?;

    let mut key = BufReader::new(private_key_pem.as_bytes());
    let private_key = rustls_pemfile::private_key(&mut key)
        .map_err(|error| TlsError::Key(error.to_string()))?
        .ok_or_else(|| TlsError::Key("the private key is missing".to_string()))?;

    // The ring provider is the one that builds without a C toolchain; the alternative
    // needs cmake and nasm, which the build machine of a LAN backend cannot rely on.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| TlsError::Certificate(error.to_string()))?
        .with_no_client_auth()
        .with_single_cert(chain, private_key)
        .map_err(|error| TlsError::Certificate(error.to_string()))?;

    Ok(Arc::new(config))
}

/// The name the certificate covers for the advertised host.
fn subject_alternative_name(host: &str) -> Result<SanType, TlsError> {
    match host.parse::<IpAddr>() {
        Ok(address) => Ok(SanType::IpAddress(address)),
        Err(_) => Ia5String::try_from(host)
            .map(SanType::DnsName)
            .map_err(|error| TlsError::Invalid(format!("the host is not a valid name: {error}"))),
    }
}

/// The name of the certificate.
fn distinguished_name(host: &str) -> DistinguishedName {
    let mut name = DistinguishedName::new();
    name.push(DnType::CommonName, format!("SpO2 Tracker LAN ({host})"));
    name
}
