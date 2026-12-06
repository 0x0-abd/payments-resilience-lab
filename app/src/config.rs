//! Configuration from environment variables, parsed once at startup.
//! A bad value stops the process immediately instead of failing on first use.

use std::env;
use std::fmt::Display;
use std::net::SocketAddr;
use std::str::FromStr;
use std::time::Duration;

pub struct Config {
    pub listen_addr: SocketAddr,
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
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        Ok(Self {
            listen_addr: var_or("LISTEN_ADDR", "0.0.0.0:8080")?,
            request_timeout: Duration::from_millis(var_or("REQUEST_TIMEOUT_MS", "10000")?),
            shutdown_drain: Duration::from_secs(var_or("SHUTDOWN_DRAIN_SECS", "5")?),
            acquirer_url: var_or("ACQUIRER_URL", "http://127.0.0.1:8180")?,
            acquirer_timeout: Duration::from_millis(var_or("ACQUIRER_TIMEOUT_MS", "2000")?),
            acquirer_retries: var_or("ACQUIRER_RETRIES", "2")?,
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
