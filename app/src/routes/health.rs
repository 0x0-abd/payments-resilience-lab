//! Kubernetes probes. See docs/notes/Design/API health and shutdown.md.

use std::sync::atomic::Ordering;

use axum::extract::State;
use axum::http::StatusCode;

use crate::AppState;

/// Liveness: the process can still answer. Checks nothing outside the process,
/// so a database outage never makes Kubernetes restart healthy pods.
pub async fn live() -> StatusCode {
    StatusCode::OK
}

/// Readiness: should this pod get traffic? 503 once shutdown has started.
/// Phase 2 adds a database check, Phase 4 a Vault check (each with a ~500 ms timeout).
pub async fn ready(State(state): State<AppState>) -> StatusCode {
    if state.shutting_down.load(Ordering::Relaxed) {
        return StatusCode::SERVICE_UNAVAILABLE;
    }
    StatusCode::OK
}
