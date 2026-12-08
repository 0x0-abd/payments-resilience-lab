pub mod health;
pub mod payments;

use axum::Router;
use axum::routing::{get, post};

use crate::AppState;

/// Client-facing routes. These get the full middleware (request id, logs,
/// metrics, timeout); see `crate::router`.
pub fn api() -> Router<AppState> {
    Router::new()
        .route("/v1/payments", post(payments::create))
        .route("/v1/payments/{id}", get(payments::get))
}

/// Called by Kubernetes every few seconds. Kept out of the middleware: they'd
/// flood the logs with a line every few seconds, and counting them would
/// inflate the success rate (the SLI) with requests no client made.
pub fn probes() -> Router<AppState> {
    Router::new()
        .route("/healthz/live", get(health::live))
        .route("/healthz/ready", get(health::ready))
}
