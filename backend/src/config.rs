use std::net::SocketAddr;
use std::path::PathBuf;

const DEFAULT_BIND_ADDRESS: &str = "127.0.0.1:8080";
const DEFAULT_DATABASE_PATH: &str = "data/spo2-tracker.sqlite3";
const DEFAULT_LOG_FILTER: &str = "info";
const DEFAULT_ADMIN_USERNAME: &str = "operator";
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
            Some(host) => host,
            None => {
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
        let admin_password = lookup("SPO2_ADMIN_PASSWORD");
        if let Some(password) = &admin_password {
            let length = password.chars().count();
            if length < MINIMUM_PASSWORD_LENGTH {
                return Err(ConfigError::WeakAdminPassword { length });
            }
        }
        Ok(ServerConfig {
            bind_address,
            advertised_host,
            database_path,
            log_filter,
            admin_username,
            admin_password,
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

    /// The operator password, when one is configured.
    ///
    /// Without a password the dashboard stays closed: the sign-in refuses every request.
    pub fn admin_password(&self) -> Option<&str> {
        self.admin_password.as_deref()
    }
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
    MissingAdvertisedHost,
    WeakAdminPassword { length: usize },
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
            ConfigError::MissingAdvertisedHost => write!(
                formatter,
                "the advertised host has to be set when the listener binds every address"
            ),
            ConfigError::WeakAdminPassword { length } => write!(
                formatter,
                "the operator password needs at least {MINIMUM_PASSWORD_LENGTH} characters, got {length}"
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
    fn refuses_a_listener_that_binds_every_address() {
        let error = ServerConfig::from_lookup(|key| {
            (key == "SPO2_BIND_ADDRESS").then(|| "0.0.0.0:8443".to_string())
        })
        .expect_err("the address of the machine is unknown");
        assert_eq!(error, ConfigError::MissingAdvertisedHost);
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
