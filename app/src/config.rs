//! Configuration from environment variables, parsed once at startup.
//! A bad value stops the process immediately instead of failing on first use.

use std::env;
use std::fmt::Display;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use sqlx::postgres::PgSslMode;

pub struct Config {
    pub listen_addr: SocketAddr,
    /// `/metrics` only (Prometheus), separate from the API port.
    pub metrics_addr: SocketAddr,
    /// Upper bound for any request. Must exceed acquirer timeout × attempts
    /// (checked at startup).
    pub request_timeout: Duration,
    /// How long to keep serving after SIGTERM while Kubernetes removes the pod from routing.
    pub shutdown_drain: Duration,
    /// Base URL of the acquirer. The default matches `make acquirer-forward`.
    pub acquirer_url: String,
    /// Per attempt.
    pub acquirer_timeout: Duration,
    /// Extra attempts after the first.
    pub acquirer_retries: u32,
    /// File holding the database URL (a mounted Secret): the credentials are
    /// never in an environment variable. See the API architecture note.
    pub database_url_file: PathBuf,
    /// `require` = always encrypted. `verify-full` (the cluster) also checks
    /// the server's certificate and name against `database_ssl_root_cert`, so
    /// nothing in between can pretend to be the database.
    pub database_ssl_mode: PgSslMode,
    /// The database's CA certificate (CloudNativePG's own CA).
    pub database_ssl_root_cert: Option<PathBuf>,
    /// Per pod. Connection budget: replicas × this < Postgres max_connections.
    pub db_max_connections: u32,
    /// Must be https:// (checked at startup).
    pub vault_addr: String,
    /// Vault role for the Kubernetes login.
    pub vault_role: String,
    /// The pod's service-account token for audience `vault` (projected volume).
    pub vault_jwt_file: PathBuf,
    /// Our internal CA: the only CA trusted for Vault's certificate.
    pub vault_ca_file: PathBuf,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        Ok(Self {
            listen_addr: var_or("LISTEN_ADDR", "0.0.0.0:8080")?,
            metrics_addr: var_or("METRICS_ADDR", "0.0.0.0:9090")?,
            request_timeout: Duration::from_millis(var_or("REQUEST_TIMEOUT_MS", "10000")?),
            shutdown_drain: Duration::from_secs(var_or("SHUTDOWN_DRAIN_SECS", "5")?),
            acquirer_url: var_or("ACQUIRER_URL", "http://127.0.0.1:8180")?,
            acquirer_timeout: Duration::from_millis(var_or("ACQUIRER_TIMEOUT_MS", "2000")?),
            acquirer_retries: var_or("ACQUIRER_RETRIES", "2")?,
            database_url_file: required("DATABASE_URL_FILE")?,
            database_ssl_mode: var_or("DATABASE_SSL_MODE", "require")?,
            database_ssl_root_cert: env::var("DATABASE_SSL_ROOT_CERT").ok().map(PathBuf::from),
            db_max_connections: var_or("DB_MAX_CONNECTIONS", "10")?,
            vault_addr: required("VAULT_ADDR")?,
            vault_role: var_or("VAULT_ROLE", "payments-api")?,
            vault_jwt_file: var_or("VAULT_JWT_FILE", "/var/run/secrets/vault/token")?,
            vault_ca_file: var_or("VAULT_CA_FILE", "/var/run/secrets/vault/ca.crt")?,
        })
    }
}

fn var_or<T>(name: &str, default: &str) -> Result<T, String>
where
    T: FromStr,
    T::Err: Display,
{
    let raw = env::var(name).unwrap_or_else(|_| default.to_owned());
    raw.parse()
        .map_err(|e| format!("{name}={raw:?} is invalid: {e}"))
}

fn required<T>(name: &str) -> Result<T, String>
where
    T: FromStr,
    T::Err: Display,
{
    let raw = env::var(name).map_err(|_| format!("{name} is required"))?;
    raw.parse()
        .map_err(|e| format!("{name}={raw:?} is invalid: {e}"))
}
