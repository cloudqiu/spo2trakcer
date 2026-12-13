use std::net::SocketAddr;
use std::path::PathBuf;

const DEFAULT_BIND_ADDRESS: &str = "127.0.0.1:8080";
const DEFAULT_DATABASE_PATH: &str = "data/spo2-tracker.sqlite3";
const DEFAULT_LOG_FILTER: &str = "info";
const DEFAULT_ADMIN_USERNAME: &str = "operator";
const DEFAULT_SUBJECT_TIME_ZONE: &str = "UTC";
const MINIMUM_PASSWORD_LENGTH: usize = 12;

/// The service configuration, read from the environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerConfig {
    bind_address: SocketAddr,
    advertised_host: String,
    database_path: PathBuf,
    log_filter: String,
    admin_username: String,
    admin_password: Option<String>,
    subject_time_zone: String,
    certificate_path: Option<PathBuf>,
    private_key_path: Option<PathBuf>,
}

impl ServerConfig {
    /// Reads the configuration from the process environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Reads the configuration from an arbitrary lookup, which keeps the rules testable.
    pub fn from_lookup<F>(lookup: F) -> Result<Self, ConfigError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let bind_address =
            lookup("SPO2_BIND_ADDRESS").unwrap_or_else(|| DEFAULT_BIND_ADDRESS.to_string());
        let bind_address = bind_address
            .parse()
            .map_err(|_| ConfigError::InvalidBindAddress(bind_address.clone()))?;
        let advertised_host = match lookup("SPO2_ADVERTISED_HOST") {
            // An empty host is no host, so the service refuses to start rather
            // than telling the phones an address that does not exist.
            Some(host) if !host.trim().is_empty() => host.trim().to_string(),
            Some(_) | None => {
                let host = default_advertised_host(&bind_address);
                if is_unspecified(&host) {
                    return Err(ConfigError::MissingAdvertisedHost);
                }
                host
            }
        };
        let database_path = lookup("SPO2_DATABASE_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(DEFAULT_DATABASE_PATH));
        let log_filter =
            lookup("SPO2_LOG_FILTER").unwrap_or_else(|| DEFAULT_LOG_FILTER.to_string());
        let admin_username =
            lookup("SPO2_ADMIN_USERNAME").unwrap_or_else(|| DEFAULT_ADMIN_USERNAME.to_string());
        let subject_time_zone = lookup("SPO2_SUBJECT_TIME_ZONE")
            .unwrap_or_else(|| DEFAULT_SUBJECT_TIME_ZONE.to_string());
        if subject_time_zone.parse::<chrono_tz::Tz>().is_err() {
            return Err(ConfigError::InvalidSubjectTimeZone(subject_time_zone));
        }
        let admin_password = lookup("SPO2_ADMIN_PASSWORD");
        if let Some(password) = &admin_password {
            let length = password.chars().count();
            if length < MINIMUM_PASSWORD_LENGTH {
                return Err(ConfigError::WeakAdminPassword { length });
            }
        }
        let certificate_path = path_setting(&lookup, "SPO2_TLS_CERTIFICATE_PATH");
        let private_key_path = path_setting(&lookup, "SPO2_TLS_PRIVATE_KEY_PATH");
        if certificate_path.is_some() != private_key_path.is_some() {
            return Err(ConfigError::IncompleteCertificate);
        }

        Ok(ServerConfig {
            bind_address,
            advertised_host,
            database_path,
            log_filter,
            admin_username,
            admin_password,
            subject_time_zone,
            certificate_path,
            private_key_path,
        })
    }

    pub fn bind_address(&self) -> SocketAddr {
        self.bind_address
    }

    /// The host the phones and the dashboard are told to reach.
    pub fn advertised_host(&self) -> &str {
        &self.advertised_host
    }

    pub fn database_path(&self) -> &PathBuf {
        &self.database_path
    }

    pub fn log_filter(&self) -> &str {
        &self.log_filter
    }

    /// The name the operator signs in with.
    pub fn admin_username(&self) -> &str {
        &self.admin_username
    }

    /// The time zone of the subject, which decides the tracking day of a reading.
    pub fn subject_time_zone(&self) -> &str {
        &self.subject_time_zone
    }

    /// The base URL the phones and the dashboard are told to reach.
    pub fn advertised_endpoint(&self) -> String {
        let port = self.bind_address.port();
        if port == 443 {
            format!("https://{}/api/v1", self.advertised_host)
        } else {
            format!("https://{}:{}/api/v1", self.advertised_host, port)
        }
    }

    /// The operator password, when one is configured.
    ///
    /// Without a password the dashboard stays closed: the sign-in refuses every request.
    pub fn admin_password(&self) -> Option<&str> {
        self.admin_password.as_deref()
    }

    /// The certificate the listener serves, when it comes from a file.
    pub fn certificate_path(&self) -> Option<&PathBuf> {
        self.certificate_path.as_ref()
    }

    /// The private key of that certificate, which the service takes with it.
    pub fn private_key_path(&self) -> Option<&PathBuf> {
        self.private_key_path.as_ref()
    }
}

/// Reads one path of the TLS material, treating an empty value as no value.
fn path_setting<F: Fn(&str) -> Option<String>>(lookup: &F, key: &str) -> Option<PathBuf> {
    lookup(key)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// The address the service falls back to when none is advertised.
fn default_advertised_host(bind_address: &SocketAddr) -> String {
    bind_address.ip().to_string()
}

/// Reports whether the address listens on every interface.
///
/// Such an address cannot be reached, so it cannot be the address of the certificate.
fn is_unspecified(host: &str) -> bool {
    matches!(host, "0.0.0.0" | "::" | "[::]")
}

/// Why the configuration was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    InvalidBindAddress(String),
    InvalidSubjectTimeZone(String),
    MissingAdvertisedHost,
    WeakAdminPassword { length: usize },
    IncompleteCertificate,
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigError::InvalidBindAddress(value) => {
                write!(
                    formatter,
                    "the bind address '{value}' is not a valid socket address"
                )
            }
            ConfigError::InvalidSubjectTimeZone(value) => write!(
                formatter,
                "the subject time zone '{value}' is not an IANA time zone"
            ),
            ConfigError::MissingAdvertisedHost => write!(
                formatter,
                "the advertised host has to be set when the listener binds every address"
            ),
            ConfigError::WeakAdminPassword { length } => write!(
                formatter,
                "the operator password needs at least {MINIMUM_PASSWORD_LENGTH} characters, got {length}"
            ),
            ConfigError::IncompleteCertificate => write!(
                formatter,
                "the certificate path and the private key path belong together; set both of them or neither"
            ),
        }
    }
}

impl std::error::Error for ConfigError {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn falls_back_to_the_defaults() {
        let config = ServerConfig::from_lookup(|_| None).expect("the defaults are valid");
        assert_eq!(config.bind_address().to_string(), DEFAULT_BIND_ADDRESS);
        assert_eq!(config.advertised_host(), "127.0.0.1");
        assert_eq!(
            config.database_path(),
            &PathBuf::from(DEFAULT_DATABASE_PATH)
        );
        assert_eq!(config.log_filter(), DEFAULT_LOG_FILTER);
        assert_eq!(config.admin_username(), DEFAULT_ADMIN_USERNAME);
        assert_eq!(config.admin_password(), None);
        assert_eq!(config.subject_time_zone(), DEFAULT_SUBJECT_TIME_ZONE);
    }

    #[test]
    fn reads_the_environment_values() {
        let values: HashMap<&str, String> = [
            ("SPO2_BIND_ADDRESS", "0.0.0.0:8443".to_string()),
            ("SPO2_DATABASE_PATH", "data/other.sqlite3".to_string()),
            ("SPO2_LOG_FILTER", "debug".to_string()),
            ("SPO2_ADVERTISED_HOST", "192.168.1.42".to_string()),
            ("SPO2_ADMIN_USERNAME", "carer".to_string()),
            ("SPO2_ADMIN_PASSWORD", "correct horse battery".to_string()),
            ("SPO2_SUBJECT_TIME_ZONE", "Asia/Shanghai".to_string()),
        ]
        .into_iter()
        .collect();

        let config =
            ServerConfig::from_lookup(|key| values.get(key).cloned()).expect("valid values");
        assert_eq!(config.bind_address().to_string(), "0.0.0.0:8443");
        assert_eq!(config.advertised_host(), "192.168.1.42");
        assert_eq!(config.database_path(), &PathBuf::from("data/other.sqlite3"));
        assert_eq!(config.log_filter(), "debug");
        assert_eq!(config.admin_username(), "carer");
        assert_eq!(config.admin_password(), Some("correct horse battery"));
        assert_eq!(config.subject_time_zone(), "Asia/Shanghai");
    }

    #[test]
    fn rejects_an_invalid_bind_address() {
        let error = ServerConfig::from_lookup(|key| {
            (key == "SPO2_BIND_ADDRESS").then(|| "not-an-address".to_string())
        })
        .expect_err("an invalid address");
        assert_eq!(
            error,
            ConfigError::InvalidBindAddress("not-an-address".to_string())
        );
    }

    #[test]
    fn rejects_a_short_operator_password() {
        let error = ServerConfig::from_lookup(|key| {
            (key == "SPO2_ADMIN_PASSWORD").then(|| "short".to_string())
        })
        .expect_err("a short password");
        assert_eq!(error, ConfigError::WeakAdminPassword { length: 5 });
    }

    #[test]
    fn refuses_an_unknown_subject_time_zone() {
        let error = ServerConfig::from_lookup(|key| {
            (key == "SPO2_SUBJECT_TIME_ZONE").then(|| "Middle Earth".to_string())
        })
        .expect_err("an unknown time zone");
        assert_eq!(
            error,
            ConfigError::InvalidSubjectTimeZone("Middle Earth".to_string())
        );
    }

    #[test]
    fn the_endpoint_follows_the_advertised_host_and_the_port() {
        let config = ServerConfig::from_lookup(|key| match key {
            "SPO2_ADVERTISED_HOST" => Some("192.168.1.42".to_string()),
            "SPO2_BIND_ADDRESS" => Some("0.0.0.0:8443".to_string()),
            _ => None,
        })
        .expect("valid values");
        assert_eq!(
            config.advertised_endpoint(),
            "https://192.168.1.42:8443/api/v1"
        );
    }

    #[test]
    fn refuses_an_empty_advertised_host() {
        let error = ServerConfig::from_lookup(|key| match key {
            "SPO2_BIND_ADDRESS" => Some("0.0.0.0:8443".to_string()),
            "SPO2_ADVERTISED_HOST" => Some("  ".to_string()),
            _ => None,
        })
        .expect_err("an empty host is no host");
        assert_eq!(error, ConfigError::MissingAdvertisedHost);
    }

    #[test]
    fn refuses_a_listener_that_binds_every_address() {
        let error = ServerConfig::from_lookup(|key| {
            (key == "SPO2_BIND_ADDRESS").then(|| "0.0.0.0:8443".to_string())
        })
        .expect_err("the address of the machine is unknown");
        assert_eq!(error, ConfigError::MissingAdvertisedHost);
    }

    #[test]
    fn reads_the_paths_of_the_certificate() {
        let config = ServerConfig::from_lookup(|key| match key {
            "SPO2_TLS_CERTIFICATE_PATH" => Some("/certs/fullchain.pem".to_string()),
            "SPO2_TLS_PRIVATE_KEY_PATH" => Some("/certs/instance.key".to_string()),
            _ => None,
        })
        .expect("valid values");
        assert_eq!(
            config.certificate_path(),
            Some(&PathBuf::from("/certs/fullchain.pem"))
        );
        assert_eq!(
            config.private_key_path(),
            Some(&PathBuf::from("/certs/instance.key"))
        );
    }

    #[test]
    fn the_certificate_is_optional() {
        let config = ServerConfig::from_lookup(|_| None).expect("the defaults are valid");
        assert_eq!(config.certificate_path(), None);
        assert_eq!(config.private_key_path(), None);
    }

    #[test]
    fn treats_an_empty_path_as_no_path() {
        let config = ServerConfig::from_lookup(|key| match key {
            "SPO2_TLS_CERTIFICATE_PATH" | "SPO2_TLS_PRIVATE_KEY_PATH" => Some("  ".to_string()),
            _ => None,
        })
        .expect("an empty value is no value");
        assert_eq!(config.certificate_path(), None);
        assert_eq!(config.private_key_path(), None);
    }

    #[test]
    fn refuses_half_of_the_certificate() {
        let error = ServerConfig::from_lookup(|key| {
            (key == "SPO2_TLS_CERTIFICATE_PATH").then(|| "/certs/fullchain.pem".to_string())
        })
        .expect_err("the key is missing");
        assert_eq!(error, ConfigError::IncompleteCertificate);
    }

    #[test]
    fn the_advertised_host_follows_the_bind_address() {
        let config = ServerConfig::from_lookup(|key| {
            (key == "SPO2_BIND_ADDRESS").then(|| "192.168.1.42:8443".to_string())
        })
        .expect("a valid address");
        assert_eq!(config.advertised_host(), "192.168.1.42");
    }
}
