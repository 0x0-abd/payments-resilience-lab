//! What the mock acquirer does. See docs/notes/Decisions/Mock acquirer design.md.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use metrics_exporter_prometheus::PrometheusHandle;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How long an "ambiguous" request hangs: far past the API's 2 s timeout, but
/// short enough to finish within the pod's 30 s shutdown grace period.
const AMBIGUOUS_HANG: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct AppState {
    /// Every authorization, by our payment ID (the idempotency key).
    /// In memory: lost on restart. Phase 6 decides how it survives one.
    pub authorizations: Arc<Mutex<HashMap<String, Authorization>>>,
    pub faults: Arc<RwLock<Faults>>,
    pub shutting_down: Arc<AtomicBool>,
    pub metrics: PrometheusHandle,
}

impl AppState {
    pub fn new(faults: Faults, metrics: PrometheusHandle) -> Self {
        Self {
            authorizations: Arc::default(),
            faults: Arc::new(RwLock::new(faults)),
            shutting_down: Arc::default(),
            metrics,
        }
    }
}

/// Fault injection settings. Posting to /admin/faults replaces all of them:
/// fields left out go back to 0, so `{}` switches every fault off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Faults {
    /// Extra delay before answering, in milliseconds.
    pub latency_ms: u64,
    /// Share of requests (0.0–1.0) answered with 503 and NOT recorded.
    pub error_rate: f64,
    /// Share of requests (0.0–1.0) that are recorded (the card is "charged")
    /// but then never answered in time: the outcome is unknown to the caller.
    pub ambiguous_rate: f64,
}

impl Faults {
    fn validate(&self) -> Result<(), &'static str> {
        let rate_ok = |r: f64| (0.0..=1.0).contains(&r);
        if !rate_ok(self.error_rate) || !rate_ok(self.ambiguous_rate) {
            return Err("rates must be between 0.0 and 1.0");
        }
        if self.latency_ms > 60_000 {
            return Err("latency_ms must be at most 60000");
        }
        Ok(())
    }
}

#[derive(Deserialize)]
pub struct AuthorizeRequest {
    amount_minor: i64,
    currency: String,
    /// Only the last four digits: the mock never sees a full card number.
    card_last4: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Authorization {
    payment_id: String,
    status: &'static str,
    /// Why it was declined, e.g. "insufficient_funds". Absent when approved.
    #[serde(skip_serializing_if = "Option::is_none")]
    decline_reason: Option<&'static str>,
    acquirer_ref: String,
    amount_minor: i64,
    currency: String,
    card_last4: String,
}

/// Port 8080: what the payments API (and later reconciliation) calls.
pub fn api_router(state: AppState) -> Router {
    Router::new()
        .route("/authorize", post(authorize))
        .route("/authorizations/{payment_id}", get(lookup))
        .route("/healthz/live", get(|| async { StatusCode::OK }))
        .route("/healthz/ready", get(ready))
        .route(
            "/metrics",
            get(|State(s): State<AppState>| async move { s.metrics.render() }),
        )
        .with_state(state)
}

/// Port 8081: the fault panel. Bound to 127.0.0.1 inside the pod, so only
/// `kubectl port-forward` reaches it, never another pod.
pub fn admin_router(state: AppState) -> Router {
    Router::new()
        .route("/admin/faults", get(get_faults).post(set_faults))
        .with_state(state)
}

/// `POST /authorize`, idempotent by the `Idempotency-Key` header (our payment ID).
async fn authorize(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<AuthorizeRequest>,
) -> Response {
    let header = |name| headers.get(name).and_then(|v| v.to_str().ok());
    let Some(payment_id) = header("idempotency-key").map(str::to_owned) else {
        return error(
            StatusCode::BAD_REQUEST,
            "Idempotency-Key header is required",
        );
    };
    // Logged so a request can be followed across the API and the acquirer.
    let request_id = header("x-request-id").unwrap_or("-").to_owned();
    if req.amount_minor <= 0 {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "amount_minor must be positive",
        );
    }

    let faults = *state.faults.read().expect("faults lock poisoned");
    if faults.latency_ms > 0 {
        tokio::time::sleep(Duration::from_millis(faults.latency_ms)).await;
    }
    if fastrand::f64() < faults.error_rate {
        metrics::counter!("acquirer_faults_injected_total", "type" => "error").increment(1);
        tracing::warn!(%payment_id, %request_id, "injected error, nothing recorded");
        return error(StatusCode::SERVICE_UNAVAILABLE, "injected failure");
    }

    // Look up or create under one lock: a retry with the same payment ID gets
    // the stored result and never creates a second authorization.
    let (auth, is_new) = {
        let mut auths = state
            .authorizations
            .lock()
            .expect("authorizations lock poisoned");
        match auths.get(&payment_id) {
            Some(existing) => (existing.clone(), false),
            None => {
                let auth = decide(&payment_id, req);
                auths.insert(payment_id.clone(), auth.clone());
                (auth, true)
            }
        }
    };
    if is_new {
        metrics::counter!("acquirer_authorizations_total", "status" => auth.status).increment(1);
    }
    tracing::info!(%payment_id, %request_id, status = auth.status, replay = !is_new, "authorize");

    if fastrand::f64() < faults.ambiguous_rate {
        // The dangerous case: the authorization is recorded above, but the
        // caller times out long before this answer arrives.
        metrics::counter!("acquirer_faults_injected_total", "type" => "ambiguous").increment(1);
        tracing::warn!(%payment_id, %request_id, "injected ambiguous outcome: recorded, now hanging");
        tokio::time::sleep(AMBIGUOUS_HANG).await;
    }
    Json(auth).into_response()
}

/// Approve, unless the amount ends in 51 ("magic amount", like real
/// acquirer sandboxes): then decline for insufficient funds.
fn decide(payment_id: &str, req: AuthorizeRequest) -> Authorization {
    let declined = req.amount_minor % 100 == 51;
    Authorization {
        payment_id: payment_id.to_owned(),
        status: if declined { "declined" } else { "approved" },
        decline_reason: declined.then_some("insufficient_funds"),
        acquirer_ref: format!("acq_{}", uuid::Uuid::new_v4().simple()),
        amount_minor: req.amount_minor,
        currency: req.currency,
        card_last4: req.card_last4,
    }
}

/// `GET /authorizations/{payment_id}`: 404 means "never authorized here".
async fn lookup(State(state): State<AppState>, Path(payment_id): Path<String>) -> Response {
    let auths = state
        .authorizations
        .lock()
        .expect("authorizations lock poisoned");
    match auths.get(&payment_id) {
        Some(auth) => Json(auth.clone()).into_response(),
        None => error(
            StatusCode::NOT_FOUND,
            "no authorization for this payment id",
        ),
    }
}

async fn ready(State(state): State<AppState>) -> StatusCode {
    if state.shutting_down.load(Ordering::Relaxed) {
        StatusCode::SERVICE_UNAVAILABLE
    } else {
        StatusCode::OK
    }
}

async fn get_faults(State(state): State<AppState>) -> Json<Faults> {
    Json(*state.faults.read().expect("faults lock poisoned"))
}

async fn set_faults(State(state): State<AppState>, Json(new): Json<Faults>) -> Response {
    if let Err(message) = new.validate() {
        return error(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    *state.faults.write().expect("faults lock poisoned") = new;
    tracing::warn!(?new, "faults changed");
    Json(new).into_response()
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use serde_json::Value;
    use tower::ServiceExt;

    fn state(faults: Faults) -> AppState {
        let recorder = metrics_exporter_prometheus::PrometheusBuilder::new().build_recorder();
        AppState::new(faults, recorder.handle())
    }

    async fn call(app: &Router, req: Request<Body>) -> (StatusCode, Value) {
        let res = app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    fn authorize_req(payment_id: &str, amount_minor: i64) -> Request<Body> {
        let body = json!({ "amount_minor": amount_minor, "currency": "EUR", "card_last4": "1111" });
        Request::post("/authorize")
            .header("content-type", "application/json")
            .header("idempotency-key", payment_id)
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    fn get(uri: &str) -> Request<Body> {
        Request::get(uri).body(Body::empty()).unwrap()
    }

    #[tokio::test]
    async fn approves_and_records() {
        let app = api_router(state(Faults::default()));
        let (status, auth) = call(&app, authorize_req("p-1", 1999)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(auth["status"], "approved");

        let (status, found) = call(&app, get("/authorizations/p-1")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(found, auth);
        assert_eq!(
            call(&app, get("/authorizations/p-2")).await.0,
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn same_payment_id_returns_same_authorization() {
        let app = api_router(state(Faults::default()));
        let (_, first) = call(&app, authorize_req("p-1", 1999)).await;
        let (_, second) = call(&app, authorize_req("p-1", 1999)).await;
        assert_eq!(first["acquirer_ref"], second["acquirer_ref"]);
    }

    #[tokio::test]
    async fn magic_amount_declines() {
        let app = api_router(state(Faults::default()));
        let (_, auth) = call(&app, authorize_req("p-1", 1051)).await;
        assert_eq!(auth["status"], "declined");
        assert_eq!(auth["decline_reason"], "insufficient_funds");
    }

    #[tokio::test]
    async fn injected_error_records_nothing() {
        let app = api_router(state(Faults {
            error_rate: 1.0,
            ..Faults::default()
        }));
        assert_eq!(
            call(&app, authorize_req("p-1", 1999)).await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            call(&app, get("/authorizations/p-1")).await.0,
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test(start_paused = true)]
    async fn ambiguous_records_then_hangs() {
        let state = state(Faults {
            ambiguous_rate: 1.0,
            ..Faults::default()
        });
        let app = api_router(state.clone());
        // Like the API: give up after 2 s. Time is simulated, so the test is instant.
        let attempt = tokio::time::timeout(
            Duration::from_secs(2),
            call(&app, authorize_req("p-1", 1999)),
        )
        .await;
        assert!(attempt.is_err(), "the caller should time out");
        // ...but the card was "charged": reconciliation would find it.
        assert!(state.authorizations.lock().unwrap().contains_key("p-1"));
    }

    #[tokio::test]
    async fn admin_rejects_invalid_faults() {
        let app = admin_router(state(Faults::default()));
        let req = Request::post("/admin/faults")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"error_rate": 1.5}"#))
            .unwrap();
        assert_eq!(call(&app, req).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    }
}
