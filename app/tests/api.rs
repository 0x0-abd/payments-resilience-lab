//! Drives the real router in-process: no network, no server.

mod common;

use std::sync::atomic::Ordering;

use axum::http::StatusCode;
use common::{TEST_PAN, app, create, get, send, valid_body};
use serde_json::{Value, json};

#[tokio::test]
async fn liveness_and_readiness() {
    let (app, state, _) = app().await;
    assert_eq!(send(&app, get("/healthz/live")).await.0, StatusCode::OK);
    assert_eq!(send(&app, get("/healthz/ready")).await.0, StatusCode::OK);

    state.shutting_down.store(true, Ordering::Relaxed);
    assert_eq!(
        send(&app, get("/healthz/ready")).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    // Liveness must stay 200: a draining pod is not broken.
    assert_eq!(send(&app, get("/healthz/live")).await.0, StatusCode::OK);
}

#[tokio::test]
async fn create_then_get_payment() {
    let (app, _, _) = app().await;
    let (status, _, body) = send(&app, create(Some("k-1"), &valid_body())).await;
    assert_eq!(status, StatusCode::CREATED);
    let created: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(created["status"], "authorized");
    assert_eq!(created["card_last4"], "1111");
    assert_eq!(created["amount_minor"], 1999);

    let id = created["id"].as_str().unwrap();
    let (status, _, body) = send(&app, get(&format!("/v1/payments/{id}"))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap(), created);
}

#[tokio::test]
async fn same_idempotency_key_returns_original_payment() {
    let (app, _, _) = app().await;
    let (_, replayed, first) = send(&app, create(Some("k-2"), &valid_body())).await;
    assert_eq!(replayed, None);
    let (status, replayed, second) = send(&app, create(Some("k-2"), &valid_body())).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(replayed.as_deref(), Some("true"));
    assert_eq!(first, second, "a retry must not create a second payment");
}

#[tokio::test]
async fn rejects_invalid_requests() {
    let (app, _, _) = app().await;
    let cases = [
        (None, valid_body(), StatusCode::BAD_REQUEST),
        (
            Some("k"),
            json!({ "amount_minor": 0, "currency": "EUR", "card_number": TEST_PAN }).to_string(),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            Some("k"),
            json!({ "amount_minor": 100, "currency": "eur", "card_number": TEST_PAN }).to_string(),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            Some("k"),
            json!({ "amount_minor": 100, "currency": "EUR", "card_number": "4111111111111112" })
                .to_string(),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (Some("k"), "not json".to_owned(), StatusCode::BAD_REQUEST),
    ];
    for (key, body, expected) in cases {
        let (status, _, _) = send(&app, create(key, &body)).await;
        assert_eq!(status, expected, "body: {body}");
    }
    assert_eq!(
        send(&app, get(&format!("/v1/payments/{}", uuid::Uuid::new_v4())))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn metrics_use_route_templates() {
    let (app, state, _) = app().await;
    let id = uuid::Uuid::new_v4();
    send(&app, get(&format!("/v1/payments/{id}"))).await;

    let (status, _, metrics) = send(&metrics_app(&state), get("/metrics")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        metrics.contains(r#"route="/v1/payments/{id}""#),
        "{metrics}"
    );
    assert!(
        !metrics.contains(&id.to_string()),
        "raw ids must not become labels"
    );
    assert!(
        metrics.contains("http_request_duration_seconds_bucket"),
        "histogram, not summary"
    );
}

/// Probes and scrapes aren't client traffic: they must not count in the SLI.
#[tokio::test]
async fn probes_are_not_counted() {
    let (app, state, _) = app().await;
    send(&app, get("/healthz/live")).await;
    send(&app, get("/healthz/ready")).await;
    let (_, _, metrics) = send(&metrics_app(&state), get("/metrics")).await;
    assert!(!metrics.contains(r#"route="/healthz"#), "{metrics}");
    assert!(!metrics.contains(r#"route="/metrics""#), "{metrics}");
}

/// `/metrics` is only on the metrics port (9090), so a NetworkPolicy can let
/// Prometheus scrape without letting it call the payments API.
#[tokio::test]
async fn metrics_are_not_on_the_api_port() {
    let (app, _, _) = app().await;
    assert_eq!(send(&app, get("/metrics")).await.0, StatusCode::NOT_FOUND);
}

fn metrics_app(state: &payments_api::AppState) -> axum::Router {
    payments_api::metrics_router(state.metrics.clone())
}
