//! Kubernetes probes. See docs/notes/Design/API health and shutdown.md.

use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;

use crate::AppState;

/// Liveness: the process can still answer. Checks nothing outside the process,
/// so a database outage never makes Kubernetes restart healthy pods.
pub async fn live() -> StatusCode {
    StatusCode::OK
}

/// Readiness: should this pod get traffic? 503 once shutdown has started, or
/// when the database doesn't answer.
///
/// Deliberately NOT checked:
/// - the acquirer. If it's down we still answer (`202 pending`); making
///   readiness depend on a third party would turn its outage into ours.
/// - Vault. If it's sealed, new payments get 503 but reading payments still
///   works. Unready pods would serve nothing at all.
pub async fn ready(State(state): State<AppState>) -> StatusCode {
    if state.shutting_down.load(Ordering::Relaxed) {
        return StatusCode::SERVICE_UNAVAILABLE;
    }
    // Shorter than the probe's own 2 s timeout, so Kubernetes gets a clear
    // 503 rather than a timed-out probe.
    match tokio::time::timeout(Duration::from_millis(500), state.repo.ping()).await {
        Ok(Ok(())) => StatusCode::OK,
        Ok(Err(e)) => {
            tracing::warn!(error = %e, "readiness: database check failed");
            StatusCode::SERVICE_UNAVAILABLE
        }
        Err(_) => {
            tracing::warn!("readiness: database check timed out");
            StatusCode::SERVICE_UNAVAILABLE
        }
    }
}
