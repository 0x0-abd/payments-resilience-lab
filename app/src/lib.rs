//! payments-api: a small payments service, operated on k3d.
//!
//! `main.rs` only wires things together. Everything here is a library so the
//! integration tests in `tests/` can drive the real router in-process.

pub mod acquirer;
pub mod config;
pub mod domain;
pub mod error;
pub mod repo;
pub mod routes;
pub mod telemetry;
pub mod vault;

use std::sync::{Arc, atomic::AtomicBool};
use std::time::Duration;

use axum::Router;
use axum::http::{HeaderName, StatusCode};
use metrics_exporter_prometheus::PrometheusHandle;
use tower::ServiceBuilder;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::{DefaultOnResponse, TraceLayer};
use tracing::Level;

/// Shared by every request. Cloning is cheap: each field is a handle (Arc inside).
#[derive(Clone)]
pub struct AppState {
    pub repo: repo::PgRepo,
    pub acquirer: acquirer::AcquirerClient,
    pub vault: vault::VaultClient,
    pub metrics: PrometheusHandle,
    /// Set on SIGTERM; `/healthz/ready` then returns 503 so Kubernetes stops routing to us.
    pub shutting_down: Arc<AtomicBool>,
}

/// reqwest is built without a crypto backend of its own (see Cargo.toml), so
/// every HTTP client needs this first. Installing twice is harmless.
/// `ring` is deprecated in rustls for lacking post-quantum key exchange (only
/// aws-lc-rs has it); sqlx uses ring too. Fine for in-cluster hops.
pub(crate) fn install_tls_backend() {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
}

pub const REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");

/// The full HTTP stack: routes plus middleware.
///
/// Only the client-facing routes (`routes::api`) get the middleware below;
/// the probes (`routes::probes`) are merged in without it. `/metrics` is on
/// its own port: see `metrics_router`.
///
/// Middleware order, outer to inner (a request passes through them top to bottom):
/// 1. set `x-request-id` (keeps the caller's id, or generates a UUID), copy it to the response
/// 2. tracing: one span per request carrying the request id, one log line per response
/// 3. metrics: outside the timeout, so requests that time out still count in the SLI
/// 4. timeout: bounds every request, which also bounds how long shutdown waits
pub fn router(state: AppState, request_timeout: Duration) -> Router {
    let middleware = ServiceBuilder::new()
        .layer(SetRequestIdLayer::new(REQUEST_ID, MakeRequestUuid))
        .layer(PropagateRequestIdLayer::new(REQUEST_ID))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(telemetry::make_span)
                .on_response(DefaultOnResponse::new().level(Level::INFO)),
        )
        .layer(axum::middleware::from_fn(telemetry::track_metrics))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::SERVICE_UNAVAILABLE,
            request_timeout,
        ));

    routes::api()
        .layer(middleware)
        .merge(routes::probes())
        .with_state(state)
}

/// `/metrics` alone, served on its own port (9090). NetworkPolicies filter by
/// port, not path: Prometheus may reach 9090 only, and only Traefik may reach
/// the API on 8080.
pub fn metrics_router(metrics: PrometheusHandle) -> Router {
    Router::new().route(
        "/metrics",
        axum::routing::get(move || std::future::ready(metrics.render())),
    )
}
