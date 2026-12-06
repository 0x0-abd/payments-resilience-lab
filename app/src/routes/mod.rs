pub mod health;
pub mod payments;

use axum::Router;
use axum::extract::State;
use axum::routing::{get, post};

use crate::AppState;

/// Client-facing routes. These get the full middleware (request id, logs,
/// metrics, timeout); see `crate::router`.
pub fn api() -> Router<AppState> {
    Router::new()
        .route("/v1/payments", post(payments::create))
        .route("/v1/payments/{id}", get(payments::get))
}

/// Called by Kubernetes (probes) and Prometheus (scrapes) every few seconds.
/// Kept out of the middleware: they'd flood the logs with a line every few
/// seconds, and counting them would inflate the success rate (the SLI) with
/// requests no client made.
pub fn ops() -> Router<AppState> {
    Router::new()
        .route("/healthz/live", get(health::live))
        .route("/healthz/ready", get(health::ready))
        // Scraped by Prometheus inside the cluster; the Ingress won't route it.
        .route("/metrics", get(metrics))
}

async fn metrics(State(state): State<AppState>) -> String {
    state.metrics.render()
}
