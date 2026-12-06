pub mod health;
pub mod payments;

use axum::Router;
use axum::extract::State;
use axum::routing::{get, post};

use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/v1/payments", post(payments::create))
        .route("/v1/payments/{id}", get(payments::get))
        .route("/healthz/live", get(health::live))
        .route("/healthz/ready", get(health::ready))
        // Scraped by Prometheus inside the cluster; the Ingress won't route it.
        .route("/metrics", get(metrics))
}

async fn metrics(State(state): State<AppState>) -> String {
    state.metrics.render()
}
