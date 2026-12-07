use std::net::SocketAddr;
use std::path::PathBuf;

const DEFAULT_BIND_ADDRESS: &str = "127.0.0.1:8080";
const DEFAULT_DATABASE_PATH: &str = "data/spo2-tracker.sqlite3";
const DEFAULT_LOG_FILTER: &str = "info";

/// The service configuration, read from the environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerConfig {
    bind_address: SocketAddr,
    database_path: PathBuf,
    log_filter: String,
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
        let database_path = lookup("SPO2_DATABASE_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(DEFAULT_DATABASE_PATH));
        let log_filter =
            lookup("SPO2_LOG_FILTER").unwrap_or_else(|| DEFAULT_LOG_FILTER.to_string());
        Ok(Self {
            bind_address,
            database_path,
            log_filter,
        })
    }

    pub fn bind_address(&self) -> SocketAddr {
        self.bind_address
    }

    pub fn database_path(&self) -> &PathBuf {
        &self.database_path
    }

    pub fn log_filter(&self) -> &str {
        &self.log_filter
    }
}

/// Why the configuration was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    InvalidBindAddress(String),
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
        assert_eq!(
            config.database_path(),
            &PathBuf::from(DEFAULT_DATABASE_PATH)
        );
        assert_eq!(config.log_filter(), DEFAULT_LOG_FILTER);
    }

    #[test]
    fn reads_the_environment_values() {
        let values: HashMap<&str, String> = [
            ("SPO2_BIND_ADDRESS", "0.0.0.0:8443".to_string()),
            ("SPO2_DATABASE_PATH", "data/other.sqlite3".to_string()),
            ("SPO2_LOG_FILTER", "debug".to_string()),
        ]
        .into_iter()
        .collect();

        let config =
            ServerConfig::from_lookup(|key| values.get(key).cloned()).expect("valid values");
        assert_eq!(config.bind_address().to_string(), "0.0.0.0:8443");
        assert_eq!(config.database_path(), &PathBuf::from("data/other.sqlite3"));
        assert_eq!(config.log_filter(), "debug");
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
}
