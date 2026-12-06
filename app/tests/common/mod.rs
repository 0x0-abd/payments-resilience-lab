//! Helpers shared by the integration tests.
#![allow(dead_code)] // each test binary uses a different subset

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use payments_api::{AppState, repo::MemoryRepo, telemetry};
use serde_json::json;
use tower::ServiceExt;

pub const TEST_PAN: &str = "4111111111111111";

pub fn app() -> (Router, AppState) {
    let state = AppState {
        repo: MemoryRepo::default(),
        metrics: telemetry::metrics_handle(),
        shutting_down: Arc::new(AtomicBool::new(false)),
    };
    (
        payments_api::router(state.clone(), Duration::from_secs(10)),
        state,
    )
}

pub async fn send(app: &Router, req: Request<Body>) -> (StatusCode, Option<String>, String) {
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let replayed = res
        .headers()
        .get("idempotent-replayed")
        .map(|v| v.to_str().unwrap().to_owned());
    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (status, replayed, String::from_utf8(body.to_vec()).unwrap())
}

pub fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).unwrap()
}

pub fn create(key: Option<&str>, body: &str) -> Request<Body> {
    let mut req = Request::post("/v1/payments").header("content-type", "application/json");
    if let Some(key) = key {
        req = req.header("idempotency-key", key);
    }
    req.body(Body::from(body.to_owned())).unwrap()
}

pub fn valid_body() -> String {
    json!({ "amount_minor": 1999, "currency": "EUR", "card_number": TEST_PAN }).to_string()
}
