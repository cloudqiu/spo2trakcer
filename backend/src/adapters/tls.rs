//! The TLS material of the LAN listener.
//!
//! The backend issues its own certificate for the address it advertises, so a phone can
//! check that the origin it reached is the one it was told to trust. The key belongs to the
//! instance and never changes, so a new LAN address keeps the same identity.
//!
//! A certificate from a certificate authority cannot be issued here: the service has no
//! client that answers a challenge of the authority. So the material is read from the files
//! that such a client keeps current, and it carries the key of the instance, which keeps the
//! fingerprint a phone was paired with.

use std::io::BufReader;
use std::net::IpAddr;
use std::path::Path;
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
    Unreadable(String),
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
            TlsError::Unreadable(reason) => {
                write!(formatter, "the file of the certificate failed: {reason}")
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

/// The material the listener serves, read from the files of a renewing client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlsMaterial {
    /// The chain, the certificate of the service first.
    pub certificate_pem: String,
    /// The key the certificate was issued for.
    pub private_key_pem: String,
    /// How many certificates the chain carries.
    pub certificate_count: usize,
}

impl TlsMaterial {
    /// Builds the material from the two texts, refusing what the listener cannot serve.
    ///
    /// The files belong to a client that renews them on its own schedule, so a half written
    /// or empty file is a state the service has to survive with a message instead of a
    /// listener that fails later.
    pub fn from_texts(certificate_pem: &str, private_key_pem: &str) -> Result<Self, TlsError> {
        let mut reader = BufReader::new(certificate_pem.as_bytes());
        let certificate_count = rustls_pemfile::certs(&mut reader)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| TlsError::Certificate(error.to_string()))?
            .len();
        if certificate_count == 0 {
            return Err(TlsError::Certificate(
                "the certificate file carries no certificate".to_string(),
            ));
        }

        let mut reader = BufReader::new(private_key_pem.as_bytes());
        let key = rustls_pemfile::private_key(&mut reader)
            .map_err(|error| TlsError::Key(error.to_string()))?;
        if key.is_none() {
            return Err(TlsError::Key(
                "the key file carries no private key".to_string(),
            ));
        }

        Ok(TlsMaterial {
            certificate_pem: certificate_pem.to_string(),
            private_key_pem: private_key_pem.to_string(),
            certificate_count,
        })
    }
}

/// Reads the material of the listener from the files of a renewing client.
pub fn read_material(
    certificate_path: &Path,
    private_key_path: &Path,
) -> Result<TlsMaterial, TlsError> {
    let certificate_pem = read_text(certificate_path)?;
    let private_key_pem = read_text(private_key_path)?;
    TlsMaterial::from_texts(&certificate_pem, &private_key_pem)
}

/// Reads a file of the TLS material as text.
fn read_text(path: &Path) -> Result<String, TlsError> {
    std::fs::read_to_string(path).map_err(|error| {
        TlsError::Unreadable(format!("{} could not be read: {error}", path.display()))
    })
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A certificate and the key of its instance, as a client would leave them.
    fn material() -> (String, String) {
        let key_pair = KeyPair::generate().expect("a key");
        let params = CertificateParams::new(vec!["spo2.example.org".to_string()])
            .expect("the parameters are valid");
        let certificate = params.self_signed(&key_pair).expect("a certificate");
        (certificate.pem(), key_pair.serialize_pem())
    }

    /// An empty directory of its own for a test that writes files.
    fn scratch(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("spo2-tls-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a directory for the test");
        path
    }

    #[test]
    fn reads_the_chain_and_the_key_of_the_listener() {
        let (certificate_pem, key_pem) = material();
        let directory = scratch("reads");
        let certificate_path = directory.join("fullchain.pem");
        let key_path = directory.join("instance.key");
        // The chain of a certificate authority carries more than the certificate of the
        // service, so the file is read as a whole.
        std::fs::write(&certificate_path, certificate_pem.repeat(2)).expect("the chain");
        std::fs::write(&key_path, &key_pem).expect("the key");

        let material = read_material(&certificate_path, &key_path).expect("readable material");

        assert_eq!(material.certificate_pem, certificate_pem.repeat(2));
        assert_eq!(material.private_key_pem, key_pem);
        assert_eq!(material.certificate_count, 2);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn refuses_a_file_without_a_certificate() {
        let (_, key_pem) = material();
        let error = TlsMaterial::from_texts("", &key_pem).expect_err("no certificate");
        assert!(matches!(error, TlsError::Certificate(_)), "{error}");
    }

    #[test]
    fn refuses_a_file_without_a_key() {
        let (certificate_pem, _) = material();
        let error = TlsMaterial::from_texts(&certificate_pem, "not a key").expect_err("no key");
        assert!(matches!(error, TlsError::Key(_)), "{error}");
    }

    #[test]
    fn names_the_file_it_could_not_read() {
        let directory = scratch("missing");
        let error = read_material(
            &directory.join("fullchain.pem"),
            &directory.join("instance.key"),
        )
        .expect_err("the file is not there");

        assert!(matches!(error, TlsError::Unreadable(_)), "{error}");
        assert!(error.to_string().contains("fullchain.pem"), "{error}");
        let _ = std::fs::remove_dir_all(&directory);
    }
}
