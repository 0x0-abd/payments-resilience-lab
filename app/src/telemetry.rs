//! Logs (JSON to stdout) and Prometheus metrics.

use std::sync::OnceLock;
use std::time::Instant;

use axum::extract::{MatchedPath, Request};
use axum::middleware::Next;
use axum::response::Response;
use metrics_exporter_prometheus::{Matcher, PrometheusBuilder, PrometheusHandle};
use tracing::Span;
use tracing_subscriber::EnvFilter;

/// JSON logs, one object per line, on stdout. In the cluster, Alloy tails them
/// into Loki. Each line includes the current span, so it carries `request_id`.
/// Level comes from `RUST_LOG`, e.g. `RUST_LOG=debug`.
pub fn init_logging() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,payments_api=debug"));
    tracing_subscriber::fmt()
        .json()
        .flatten_event(true)
        .with_current_span(true)
        .with_span_list(false)
        .with_env_filter(filter)
        .init();
}

/// The process-wide Prometheus recorder. The `metrics::counter!` and
/// `histogram!` macros write to it; `/metrics` renders it. Installed once,
/// so tests can call this repeatedly.
pub fn metrics_handle() -> PrometheusHandle {
    static HANDLE: OnceLock<PrometheusHandle> = OnceLock::new();
    HANDLE
        .get_or_init(|| {
            // Without explicit buckets the exporter renders histograms as summaries,
            // which can't be aggregated across pods. These bounds suit an API whose
            // requests take milliseconds up to the 10 s timeout.
            let buckets = [
                0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
            ];
            PrometheusBuilder::new()
                .set_buckets_for_metric(Matcher::Suffix("_seconds".into()), &buckets)
                .expect("buckets are not empty")
                .install_recorder()
                .expect("install Prometheus recorder")
        })
        .clone()
}

/// One span per request. Every log line written while handling the request
/// carries these fields, so searching Loki for a `request_id` finds them all.
pub fn make_span(req: &Request) -> Span {
    let request_id = req
        .headers()
        .get(crate::REQUEST_ID)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("-");
    tracing::info_span!(
        "request",
        request_id,
        method = %req.method(),
        // Path only: a query string could carry anything.
        path = req.uri().path(),
    )
}

/// RED metrics per route: request rate, errors (via `status`), duration.
/// The `route` label is the template (`/v1/payments/{id}`), never the raw path,
/// so payment ids don't create one time series each.
pub async fn track_metrics(req: Request, next: Next) -> Response {
    let start = Instant::now();
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map_or("unmatched", MatchedPath::as_str)
        .to_owned();
    let method = req.method().to_string();

    let response = next.run(req).await;

    let status = response.status().as_u16().to_string();
    metrics::counter!("http_requests_total", "route" => route.clone(), "method" => method, "status" => status)
        .increment(1);
    metrics::histogram!("http_request_duration_seconds", "route" => route)
        .record(start.elapsed().as_secs_f64());
    response
}
